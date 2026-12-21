package io.github.playertwo1.promptlens.agent.claude

import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AccountStatus
import io.github.playertwo1.promptlens.agent.AgentEvent
import io.github.playertwo1.promptlens.agent.AgentFailure
import io.github.playertwo1.promptlens.agent.AgentMessage
import io.github.playertwo1.promptlens.agent.AgentRequest
import io.github.playertwo1.promptlens.agent.AgentRole
import io.github.playertwo1.promptlens.agent.Capability
import io.github.playertwo1.promptlens.agent.ConnectResult
import io.github.playertwo1.promptlens.agent.MessageState
import io.github.playertwo1.promptlens.agent.SendOutcome
import io.github.playertwo1.promptlens.agent.SessionStore
import io.github.playertwo1.promptlens.agent.VaultKeys
import java.net.HttpURLConnection
import java.net.ServerSocket
import java.net.URI
import java.net.URL
import java.net.URLDecoder
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import kotlin.concurrent.thread
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import okhttp3.Call
import okhttp3.EventListener
import okhttp3.OkHttpClient
import okhttp3.mockwebserver.Dispatcher
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import okhttp3.mockwebserver.RecordedRequest
import okhttp3.mockwebserver.SocketPolicy
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class ClaudeAdapterTest {
    @get:Rule
    val tempFolder = TemporaryFolder()

    private lateinit var server: MockWebServer
    private lateinit var vault: InMemoryClaudeVault

    @Before
    fun setUp() {
        server = MockWebServer()
        server.start()
        vault = InMemoryClaudeVault()
    }

    @After
    fun tearDown() {
        server.shutdown()
    }

    @Test
    fun `connect exchanges oauth code, saves in vault and reloads accounts`() = runBlocking {
        server.enqueue(
            MockResponse()
                .setResponseCode(200)
                .setBody(
                    """
                    {
                      "access_token": "acc_123",
                      "refresh_token": "ref_456",
                      "expires_in": 3600,
                      "account": {
                        "uuid": "claude-user-1",
                        "email_address": "user@example.com",
                        "display_name": "Claude User"
                      }
                    }
                    """.trimIndent(),
                ),
        )

        val port = findFreePort()
        var now = 1_000_000L
        val adapter = ClaudeAdapter(
            vault = vault,
            endpoints = ClaudeEndpoints(
                authorizeUrl = server.url("/authorize").toString(),
                tokenUrl = server.url("/oauth/token").toString(),
                messagesUrl = server.url("/v1/messages").toString(),
            ),
            http = OkHttpClient(),
            clock = { now },
            callbackPort = port,
        )

        val result = adapter.connect { authUrl ->
            val uri = URI(authUrl)
            val state = uri.rawQuery.split("&")
                .first { it.startsWith("state=") }
                .substringAfter("state=")
                .let { URLDecoder.decode(it, "UTF-8") }

            thread(isDaemon = true) {
                val conn = URL("http://127.0.0.1:$port/callback?code=auth_code_xyz%23$state").openConnection() as HttpURLConnection
                conn.responseCode
                conn.disconnect()
            }
        }

        assertTrue(result is ConnectResult.Connected)
        val connected = result as ConnectResult.Connected
        assertEquals("claude-user-1", connected.account.ref.accountId)
        assertEquals(AccountStatus.Ready, connected.account.status)
        assertEquals(1, adapter.accounts.value.size)
        assertEquals("acc_123", vault.load("claude-user-1")?.accessToken)

        val tokenReq = server.takeRequest()
        assertEquals("/oauth/token", tokenReq.path)
        val reqBody = tokenReq.body.readUtf8()
        assertTrue(reqBody.contains("authorization_code"))
        assertTrue(reqBody.contains("auth_code_xyz"))
    }

    @Test
    fun `send refreshes expired token automatically`() = runBlocking {
        val account = ClaudeAccount(id = "acc-1", email = "a@b.com", displayName = "A")
        vault.save(account, ClaudeTokens(accessToken = "old_tok", refreshToken = "ref_tok", expiresAtMs = 1_050_000L))

        server.enqueue(
            MockResponse()
                .setResponseCode(200)
                .setBody("""{"access_token":"new_tok","refresh_token":"ref_tok_2","expires_in":3600}"""),
        )
        server.enqueue(
            MockResponse()
                .setResponseCode(200)
                .setHeader("Content-Type", "text/event-stream")
                .setBody(
                    "data: {\"type\":\"content_block_delta\",\"delta\":{\"text\":\"Olá\"}}\n\n" +
                        "data: [DONE]\n\n",
                ),
        )

        val adapter = ClaudeAdapter(
            vault = vault,
            endpoints = ClaudeEndpoints(
                tokenUrl = server.url("/oauth/token").toString(),
                messagesUrl = server.url("/v1/messages").toString(),
            ),
            http = OkHttpClient(),
            clock = { 1_000_000L },
        )
        adapter.reload()

        val events = adapter.send(
            AgentRequest(
                requestId = "r1",
                sessionId = "s1",
                account = AccountRef("claude", "acc-1"),
                model = "claude-sonnet-4-5",
                system = null,
                history = listOf(AgentMessage(AgentRole.User, "oi")),
                effort = null,
            ),
        ).toList()

        assertEquals(listOf(AgentEvent.Started, AgentEvent.Delta("Olá"), AgentEvent.Completed("Olá")), events)
        assertEquals("new_tok", vault.load("acc-1")?.accessToken)

        val refreshReq = server.takeRequest()
        assertEquals("/oauth/token", refreshReq.path)
        assertTrue(refreshReq.body.readUtf8().contains("refresh_token"))

        val msgReq = server.takeRequest()
        assertEquals("Bearer new_tok", msgReq.getHeader("Authorization"))
    }

    @Test
    fun `send includes oauth headers and parses SSE content_block_delta`() = runBlocking {
        val account = ClaudeAccount(id = "acc-2", email = "a@b.com", displayName = "A")
        vault.save(account, ClaudeTokens(accessToken = "valid_tok", refreshToken = "ref", expiresAtMs = 5_000_000L))

        server.enqueue(
            MockResponse()
                .setResponseCode(200)
                .setHeader("Content-Type", "text/event-stream")
                .setBody(
                    "event: content_block_delta\n" +
                        "data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"Parte 1 \"}}\n\n" +
                        "event: content_block_delta\n" +
                        "data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"Parte 2\"}}\n\n" +
                        "data: [DONE]\n\n",
                ),
        )

        val adapter = ClaudeAdapter(
            vault = vault,
            endpoints = ClaudeEndpoints(messagesUrl = server.url("/v1/messages").toString()),
            http = OkHttpClient(),
            clock = { 1_000_000L },
        )
        adapter.reload()

        val events = adapter.send(
            AgentRequest(
                requestId = "r2",
                sessionId = "s2",
                account = AccountRef("claude", "acc-2"),
                model = "claude-sonnet-4-5",
                system = "Seja conciso",
                history = listOf(AgentMessage(AgentRole.User, "teste")),
                effort = null,
            ),
        ).toList()

        assertEquals(
            listOf(
                AgentEvent.Started,
                AgentEvent.Delta("Parte 1 "),
                AgentEvent.Delta("Parte 2"),
                AgentEvent.Completed("Parte 1 Parte 2"),
            ),
            events,
        )

        val req = server.takeRequest()
        assertEquals("Bearer valid_tok", req.getHeader("Authorization"))
        assertTrue(req.getHeader("anthropic-beta").orEmpty().contains("oauth-2025-04-20"))
        assertEquals("2023-06-01", req.getHeader("anthropic-version"))
        assertTrue(req.getHeader("x-anthropic-billing-header").orEmpty().contains("cc_version=2.1.296.406"))
    }

    @Test
    fun `send refreshes token and retries once on HTTP 401`() = runBlocking {
        val account = ClaudeAccount(id = "acc-3", email = "a@b.com", displayName = "A")
        vault.save(account, ClaudeTokens(accessToken = "stale_tok", refreshToken = "ref_1", expiresAtMs = 5_000_000L))

        server.enqueue(MockResponse().setResponseCode(401))
        server.enqueue(
            MockResponse()
                .setResponseCode(200)
                .setBody("""{"access_token":"fresh_tok","refresh_token":"ref_2","expires_in":3600}"""),
        )
        server.enqueue(
            MockResponse()
                .setResponseCode(200)
                .setHeader("Content-Type", "text/event-stream")
                .setBody(
                    "data: {\"type\":\"content_block_delta\",\"delta\":{\"text\":\"Recuperado\"}}\n\n" +
                        "data: [DONE]\n\n",
                ),
        )

        val adapter = ClaudeAdapter(
            vault = vault,
            endpoints = ClaudeEndpoints(
                tokenUrl = server.url("/oauth/token").toString(),
                messagesUrl = server.url("/v1/messages").toString(),
            ),
            http = OkHttpClient(),
            clock = { 1_000_000L },
        )
        adapter.reload()

        val events = adapter.send(
            AgentRequest(
                requestId = "r3",
                sessionId = "s3",
                account = AccountRef("claude", "acc-3"),
                model = "claude-sonnet-4-5",
                system = null,
                history = listOf(AgentMessage(AgentRole.User, "oi")),
                effort = null,
            ),
        ).toList()

        assertEquals(
            listOf(AgentEvent.Started, AgentEvent.Delta("Recuperado"), AgentEvent.Completed("Recuperado")),
            events,
        )
        assertEquals(AccountStatus.Ready, adapter.accounts.value.first().status)
        val stored = vault.load("acc-3")
        assertEquals("fresh_tok", stored?.accessToken)
        assertEquals("ref_2", stored?.refreshToken)

        assertEquals(3, server.requestCount)
        val firstMsgReq = server.takeRequest()
        assertEquals("/v1/messages", firstMsgReq.path)
        assertEquals("Bearer stale_tok", firstMsgReq.getHeader("Authorization"))

        val refreshReq = server.takeRequest()
        assertEquals("/oauth/token", refreshReq.path)
        assertTrue(refreshReq.body.readUtf8().contains("ref_1"))

        val retryMsgReq = server.takeRequest()
        assertEquals("/v1/messages", retryMsgReq.path)
        assertEquals("Bearer fresh_tok", retryMsgReq.getHeader("Authorization"))
    }

    @Test
    fun `send marks ReauthRequired on HTTP 401 when refresh fails`() = runBlocking {
        val account = ClaudeAccount(id = "acc-3-fail", email = "a@b.com", displayName = "A")
        vault.save(account, ClaudeTokens(accessToken = "tok", refreshToken = "ref", expiresAtMs = 5_000_000L))

        server.enqueue(MockResponse().setResponseCode(401))
        server.enqueue(MockResponse().setResponseCode(400).setBody("""{"error":"invalid_grant"}"""))

        val adapter = ClaudeAdapter(
            vault = vault,
            endpoints = ClaudeEndpoints(
                tokenUrl = server.url("/oauth/token").toString(),
                messagesUrl = server.url("/v1/messages").toString(),
            ),
            http = OkHttpClient(),
            clock = { 1_000_000L },
        )
        adapter.reload()

        val events = adapter.send(
            AgentRequest(
                requestId = "r3-fail",
                sessionId = "s3-fail",
                account = AccountRef("claude", "acc-3-fail"),
                model = "claude-sonnet-4-5",
                system = null,
                history = listOf(AgentMessage(AgentRole.User, "oi")),
                effort = null,
            ),
        ).toList()

        assertEquals(listOf(AgentEvent.Started, AgentEvent.Failed(AgentFailure.ReauthRequired)), events)
        assertEquals(AccountStatus.ReauthRequired, adapter.accounts.value.first().status)
        assertEquals(2, server.requestCount)
        assertEquals("/v1/messages", server.takeRequest().path)
        assertEquals("/oauth/token", server.takeRequest().path)
    }

    @Test
    fun `send marks ReauthRequired when HTTP 401 persists on retry`() = runBlocking {
        val account = ClaudeAccount(id = "acc-3-retry-401", email = "a@b.com", displayName = "A")
        vault.save(account, ClaudeTokens(accessToken = "stale_tok", refreshToken = "ref_1", expiresAtMs = 5_000_000L))

        server.enqueue(MockResponse().setResponseCode(401))
        server.enqueue(
            MockResponse()
                .setResponseCode(200)
                .setBody("""{"access_token":"fresh_tok","refresh_token":"ref_2","expires_in":3600}"""),
        )
        server.enqueue(MockResponse().setResponseCode(401))

        val adapter = ClaudeAdapter(
            vault = vault,
            endpoints = ClaudeEndpoints(
                tokenUrl = server.url("/oauth/token").toString(),
                messagesUrl = server.url("/v1/messages").toString(),
            ),
            http = OkHttpClient(),
            clock = { 1_000_000L },
        )
        adapter.reload()

        val events = adapter.send(
            AgentRequest(
                requestId = "r3-retry-401",
                sessionId = "s3-retry-401",
                account = AccountRef("claude", "acc-3-retry-401"),
                model = "claude-sonnet-4-5",
                system = null,
                history = listOf(AgentMessage(AgentRole.User, "oi")),
                effort = null,
            ),
        ).toList()

        assertEquals(listOf(AgentEvent.Started, AgentEvent.Failed(AgentFailure.ReauthRequired)), events)
        assertEquals(AccountStatus.ReauthRequired, adapter.accounts.value.first().status)
        assertEquals(3, server.requestCount)
        assertEquals("Bearer stale_tok", server.takeRequest().getHeader("Authorization"))
        assertEquals("/oauth/token", server.takeRequest().path)
        assertEquals("Bearer fresh_tok", server.takeRequest().getHeader("Authorization"))
    }

    @Test
    fun `send marks ReauthRequired immediately on HTTP 403 without refreshing`() = runBlocking {
        val account = ClaudeAccount(id = "acc-403", email = "a@b.com", displayName = "A")
        vault.save(account, ClaudeTokens(accessToken = "tok", refreshToken = "ref", expiresAtMs = 5_000_000L))

        server.enqueue(MockResponse().setResponseCode(403))

        val adapter = ClaudeAdapter(
            vault = vault,
            endpoints = ClaudeEndpoints(
                tokenUrl = server.url("/oauth/token").toString(),
                messagesUrl = server.url("/v1/messages").toString(),
            ),
            http = OkHttpClient(),
            clock = { 1_000_000L },
        )
        adapter.reload()

        val events = adapter.send(
            AgentRequest(
                requestId = "r-403",
                sessionId = "s-403",
                account = AccountRef("claude", "acc-403"),
                model = "claude-sonnet-4-5",
                system = null,
                history = listOf(AgentMessage(AgentRole.User, "oi")),
                effort = null,
            ),
        ).toList()

        assertEquals(listOf(AgentEvent.Started, AgentEvent.Failed(AgentFailure.ReauthRequired)), events)
        assertEquals(AccountStatus.ReauthRequired, adapter.accounts.value.first().status)
        assertEquals(1, server.requestCount)
        assertEquals("/v1/messages", server.takeRequest().path)
    }

    @Test
    fun `concurrent send calls receiving HTTP 401 refresh once and both succeed`() = runBlocking {
        val account = ClaudeAccount(id = "acc-401-race", email = "r@b.com", displayName = "R")
        vault.save(
            account,
            ClaudeTokens(accessToken = "stale_tok", refreshToken = "ref_1", expiresAtMs = 5_000_000L),
        )

        val refreshCalls = AtomicInteger(0)
        server.dispatcher = object : Dispatcher() {
            override fun dispatch(request: RecordedRequest): MockResponse = when (request.path) {
                "/oauth/token" -> {
                    refreshCalls.incrementAndGet()
                    Thread.sleep(100)
                    MockResponse()
                        .setResponseCode(200)
                        .setBody("""{"access_token":"fresh_tok","refresh_token":"ref_2","expires_in":3600}""")
                }
                "/v1/messages" -> {
                    if (request.getHeader("Authorization") == "Bearer fresh_tok") {
                        MockResponse()
                            .setResponseCode(200)
                            .setHeader("Content-Type", "text/event-stream")
                            .setBody(
                                "data: {\"type\":\"content_block_delta\",\"delta\":{\"text\":\"Ok\"}}\n\n" +
                                    "data: [DONE]\n\n",
                            )
                    } else {
                        MockResponse().setResponseCode(401)
                    }
                }
                else -> MockResponse().setResponseCode(404)
            }
        }

        val adapter = ClaudeAdapter(
            vault = vault,
            endpoints = ClaudeEndpoints(
                tokenUrl = server.url("/oauth/token").toString(),
                messagesUrl = server.url("/v1/messages").toString(),
            ),
            http = OkHttpClient(),
            clock = { 1_000_000L },
        )
        adapter.reload()

        val req1 = AgentRequest(
            requestId = "r-401-concurrent-1",
            sessionId = "s1",
            account = AccountRef("claude", "acc-401-race"),
            model = "claude-sonnet-4-5",
            system = null,
            history = listOf(AgentMessage(AgentRole.User, "um")),
            effort = null,
        )
        val req2 = req1.copy(requestId = "r-401-concurrent-2", sessionId = "s2")

        val results = awaitAll(
            async(Dispatchers.Default) { adapter.send(req1).toList() },
            async(Dispatchers.Default) { adapter.send(req2).toList() },
        )

        assertEquals(1, refreshCalls.get())
        results.forEach { events ->
            assertEquals(listOf(AgentEvent.Started, AgentEvent.Delta("Ok"), AgentEvent.Completed("Ok")), events)
        }
        assertEquals(AccountStatus.Ready, adapter.accounts.value.first().status)
        val stored = vault.load("acc-401-race")
        assertEquals("fresh_tok", stored?.accessToken)
        assertEquals("ref_2", stored?.refreshToken)
    }

    @Test
    fun `cancelling connect releases callback port immediately for retry`() = runBlocking {
        server.enqueue(
            MockResponse()
                .setResponseCode(200)
                .setBody("""{"access_token":"acc_retry","refresh_token":"ref_retry","expires_in":3600,"account":{"uuid":"claude-retry"}}"""),
        )

        val port = findFreePort()
        val adapter = ClaudeAdapter(
            vault = vault,
            endpoints = ClaudeEndpoints(
                authorizeUrl = server.url("/authorize").toString(),
                tokenUrl = server.url("/oauth/token").toString(),
                messagesUrl = server.url("/v1/messages").toString(),
            ),
            http = OkHttpClient(),
            clock = { 1_000_000L },
            callbackPort = port,
        )

        val browserOpened = CompletableDeferred<Unit>()
        val firstJob = launch(Dispatchers.Default) {
            adapter.connect {
                browserOpened.complete(Unit)
            }
        }
        withTimeout(2_000L) { browserOpened.await() }

        val cancelStartNs = System.nanoTime()
        firstJob.cancelAndJoin()
        val elapsedMs = TimeUnit.NANOSECONDS.toMillis(System.nanoTime() - cancelStartNs)
        assertTrue("Expected connect cancellation to finish within 100ms, took ${elapsedMs}ms", elapsedMs < 100L)

        val retryResult = adapter.connect { authUrl ->
            val state = extractState(authUrl)
            thread(isDaemon = true) {
                val conn = URL("http://127.0.0.1:$port/callback?code=retry_code&state=$state").openConnection() as HttpURLConnection
                conn.responseCode
                conn.disconnect()
            }
        }
        assertTrue(retryResult is ConnectResult.Connected)
    }

    @Test
    fun `callback without state returns 400 Bad Request and fails login`() = runBlocking {
        val port = findFreePort()
        val adapter = ClaudeAdapter(
            vault = vault,
            endpoints = ClaudeEndpoints(
                authorizeUrl = server.url("/authorize").toString(),
                tokenUrl = server.url("/oauth/token").toString(),
            ),
            http = OkHttpClient(),
            callbackPort = port,
        )

        val responseCode = CompletableDeferred<Int>()
        val result = adapter.connect {
            thread(isDaemon = true) {
                val conn = URL("http://127.0.0.1:$port/callback?code=abc").openConnection() as HttpURLConnection
                responseCode.complete(conn.responseCode)
                conn.disconnect()
            }
        }

        assertEquals(400, withTimeout(2_000L) { responseCode.await() })
        assertEquals(ConnectResult.Failed(AgentFailure.Unexpected), result)
    }

    @Test
    fun `callback with mismatched state returns 400 Bad Request and fails login`() = runBlocking {
        val port = findFreePort()
        val adapter = ClaudeAdapter(
            vault = vault,
            endpoints = ClaudeEndpoints(
                authorizeUrl = server.url("/authorize").toString(),
                tokenUrl = server.url("/oauth/token").toString(),
            ),
            http = OkHttpClient(),
            callbackPort = port,
        )

        val responseCode = CompletableDeferred<Int>()
        val result = adapter.connect {
            thread(isDaemon = true) {
                val conn = URL("http://127.0.0.1:$port/callback?code=abc&state=wrong_state").openConnection() as HttpURLConnection
                responseCode.complete(conn.responseCode)
                conn.disconnect()
            }
        }

        assertEquals(400, withTimeout(2_000L) { responseCode.await() })
        assertEquals(ConnectResult.Failed(AgentFailure.Unexpected), result)
    }

    @Test
    fun `derived http clients share pool and configure timeouts without redirects or retries`() {
        val base = OkHttpClient()
        val adapter = ClaudeAdapter(vault = vault, http = base)

        assertSame(base.connectionPool, adapter.shortClient.connectionPool)
        assertSame(base.dispatcher, adapter.shortClient.dispatcher)
        assertSame(base.connectionPool, adapter.streamClient.connectionPool)
        assertSame(base.dispatcher, adapter.streamClient.dispatcher)

        assertFalse(adapter.shortClient.followRedirects)
        assertFalse(adapter.shortClient.followSslRedirects)
        assertFalse(adapter.shortClient.retryOnConnectionFailure)
        assertEquals(30_000, adapter.shortClient.connectTimeoutMillis)
        assertEquals(30_000, adapter.shortClient.writeTimeoutMillis)
        assertEquals(30_000, adapter.shortClient.readTimeoutMillis)
        assertEquals(30_000, adapter.shortClient.callTimeoutMillis)

        assertFalse(adapter.streamClient.followRedirects)
        assertFalse(adapter.streamClient.followSslRedirects)
        assertFalse(adapter.streamClient.retryOnConnectionFailure)
        assertEquals(30_000, adapter.streamClient.connectTimeoutMillis)
        assertEquals(30_000, adapter.streamClient.writeTimeoutMillis)
        assertEquals(300_000, adapter.streamClient.readTimeoutMillis)
        assertEquals(0, adapter.streamClient.callTimeoutMillis)
    }

    @Test
    fun `cancelling send mid-stream cancels OkHttp call and exits SessionStore Cancelling state`() = runBlocking {
        val account = ClaudeAccount(id = "acc-cancel", email = "c@b.com", displayName = "C")
        vault.save(account, ClaudeTokens(accessToken = "valid_tok", refreshToken = "ref", expiresAtMs = 5_000_000L))

        val callCanceled = AtomicBoolean(false)
        val canceledLatch = CountDownLatch(1)
        val listeningHttp = OkHttpClient.Builder()
            .eventListener(object : EventListener() {
                override fun canceled(call: Call) {
                    callCanceled.set(true)
                    canceledLatch.countDown()
                }
            })
            .build()

        val releaseServer = CountDownLatch(1)
        val streamServer = ServerSocket(0)
        val serverThread = thread(isDaemon = true) {
            try {
                streamServer.accept().use { client ->
                    val input = client.getInputStream().bufferedReader(Charsets.UTF_8)
                    while (true) {
                        val line = input.readLine() ?: break
                        if (line.isEmpty()) break
                    }
                    val firstChunk = "data: {\"type\":\"content_block_delta\",\"delta\":{\"text\":\"Parcial\"}}\n\n"
                    val chunkBytes = firstChunk.toByteArray(Charsets.UTF_8)
                    val out = client.getOutputStream()
                    out.write(
                        (
                            "HTTP/1.1 200 OK\r\n" +
                                "Content-Type: text/event-stream\r\n" +
                                "Transfer-Encoding: chunked\r\n\r\n" +
                                "${chunkBytes.size.toString(16)}\r\n"
                            ).toByteArray(Charsets.UTF_8),
                    )
                    out.write(chunkBytes)
                    out.write("\r\n".toByteArray(Charsets.UTF_8))
                    out.flush()
                    releaseServer.await(5, TimeUnit.SECONDS)
                }
            } catch (_: Exception) {
                // Expected when client cancels or server closes.
            }
        }

        try {
            val adapter = ClaudeAdapter(
                vault = vault,
                endpoints = ClaudeEndpoints(messagesUrl = "http://127.0.0.1:${streamServer.localPort}/v1/messages"),
                http = listeningHttp,
                clock = { 1_000_000L },
            )
            adapter.reload()
            assertTrue(Capability.Cancel in adapter.accounts.value.first().capabilities)

            var idCounter = 0
            val store = SessionStore(
                scope = this,
                adapters = listOf(adapter),
                redact = { it },
                newId = { "id-${++idCounter}" },
                clock = { 1_000_000L },
            )
            val sessionId = store.createSession(
                AccountRef(ClaudeAdapter.PROVIDER_ID, "acc-cancel"),
                "claude-sonnet-4-5",
                "Claude Sonnet 4.5",
            ) ?: error("session not created")

            val outcome = store.send(sessionId, "conte uma historia longa")
            assertTrue(outcome is SendOutcome.Started)

            withTimeout(3_000L) {
                while (true) {
                    val assistant = store.sessions.value.first { it.id == sessionId }
                        .messages.lastOrNull { it.role == AgentRole.Assistant }
                    if (assistant != null && assistant.text.contains("Parcial")) break
                    delay(10)
                }
            }

            store.cancel(sessionId)

            assertTrue("Expected OkHttp Call to be cancelled", canceledLatch.await(2, TimeUnit.SECONDS))
            assertTrue(callCanceled.get())

            withTimeout(2_000L) {
                while (true) {
                    val session = store.sessions.value.first { it.id == sessionId }
                    val assistant = session.messages.last { it.role == AgentRole.Assistant }
                    if (assistant.state != MessageState.Cancelling && session.activeRequestId == null) {
                        assertEquals(MessageState.Cancelled(byAccountDisconnect = false), assistant.state)
                        assertNull(session.activeRequestId)
                        break
                    }
                    delay(10)
                }
            }
        } finally {
            releaseServer.countDown()
            runCatching { streamServer.close() }
            serverThread.join(1_000L)
        }
    }

    @Test
    fun `mid-stream disconnect after headers emits Offline instead of throwing IOException`() = runBlocking {
        val account = ClaudeAccount(id = "acc-drop", email = "d@b.com", displayName = "D")
        vault.save(account, ClaudeTokens(accessToken = "valid_tok", refreshToken = "ref", expiresAtMs = 5_000_000L))

        val body = "data: {\"type\":\"content_block_delta\",\"delta\":{\"text\":\"Inicio\"}}\n\n" +
            "data: {\"type\":\"content_block_delta\",\"delta\":{\"text\":\"${"z".repeat(16_384)}\"}}\n\n"
        server.enqueue(
            MockResponse()
                .setResponseCode(200)
                .setHeader("Content-Type", "text/event-stream")
                .setBody(body)
                .setSocketPolicy(SocketPolicy.DISCONNECT_DURING_RESPONSE_BODY),
        )

        val adapter = ClaudeAdapter(
            vault = vault,
            endpoints = ClaudeEndpoints(messagesUrl = server.url("/v1/messages").toString()),
            http = OkHttpClient(),
            clock = { 1_000_000L },
        )
        adapter.reload()

        val events = adapter.send(
            AgentRequest(
                requestId = "r-drop",
                sessionId = "s-drop",
                account = AccountRef("claude", "acc-drop"),
                model = "claude-sonnet-4-5",
                system = null,
                history = listOf(AgentMessage(AgentRole.User, "oi")),
                effort = null,
            ),
        ).toList()

        assertEquals(AgentEvent.Started, events.first())
        assertEquals(AgentEvent.Failed(AgentFailure.Offline), events.last())
    }

    @Test
    fun `concurrent send calls with expired token refresh once and preserve omitted refresh token`() = runBlocking {
        val account = ClaudeAccount(id = "acc-race", email = "r@b.com", displayName = "R")
        vault.save(
            account,
            ClaudeTokens(accessToken = "expired_tok", refreshToken = "keep_this_refresh", expiresAtMs = 1_010_000L),
        )

        val refreshCalls = AtomicInteger(0)
        server.dispatcher = object : Dispatcher() {
            override fun dispatch(request: RecordedRequest): MockResponse = when (request.path) {
                "/oauth/token" -> {
                    refreshCalls.incrementAndGet()
                    Thread.sleep(100)
                    MockResponse()
                        .setResponseCode(200)
                        .setBody("""{"access_token":"fresh_tok","expires_in":3600}""")
                }
                "/v1/messages" -> MockResponse()
                    .setResponseCode(200)
                    .setHeader("Content-Type", "text/event-stream")
                    .setBody(
                        "data: {\"type\":\"content_block_delta\",\"delta\":{\"text\":\"Ok\"}}\n\n" +
                            "data: [DONE]\n\n",
                    )
                else -> MockResponse().setResponseCode(404)
            }
        }

        val adapter = ClaudeAdapter(
            vault = vault,
            endpoints = ClaudeEndpoints(
                tokenUrl = server.url("/oauth/token").toString(),
                messagesUrl = server.url("/v1/messages").toString(),
            ),
            http = OkHttpClient(),
            clock = { 1_000_000L },
        )
        adapter.reload()

        val req1 = AgentRequest(
            requestId = "r-concurrent-1",
            sessionId = "s1",
            account = AccountRef("claude", "acc-race"),
            model = "claude-sonnet-4-5",
            system = null,
            history = listOf(AgentMessage(AgentRole.User, "um")),
            effort = null,
        )
        val req2 = req1.copy(requestId = "r-concurrent-2", sessionId = "s2")

        val results = awaitAll(
            async(Dispatchers.Default) { adapter.send(req1).toList() },
            async(Dispatchers.Default) { adapter.send(req2).toList() },
        )

        assertEquals(1, refreshCalls.get())
        results.forEach { events ->
            assertEquals(listOf(AgentEvent.Started, AgentEvent.Delta("Ok"), AgentEvent.Completed("Ok")), events)
        }
        val stored = vault.load("acc-race")
        assertEquals("fresh_tok", stored?.accessToken)
        assertEquals("keep_this_refresh", stored?.refreshToken)
    }

    @Test
    fun `reload with three accounts in KeystoreClaudeVault performs exactly one decryption`() = runBlocking {
        val dir = tempFolder.newFolder("claude-vault")
        val keys = CountingClaudeVaultKeys()
        val keystoreVault = KeystoreClaudeVault(dir, keys)
        keystoreVault.save(
            ClaudeAccount(id = "a1", email = "a1@example.com", displayName = "Conta 1"),
            ClaudeTokens(accessToken = "t1", refreshToken = "r1", expiresAtMs = 5_000_000L),
        )
        keystoreVault.save(
            ClaudeAccount(id = "a2", email = "a2@example.com", displayName = "Conta 2"),
            ClaudeTokens(accessToken = "t2", refreshToken = "r2", expiresAtMs = 5_000_000L),
        )
        keystoreVault.save(
            ClaudeAccount(id = "a3", email = "a3@example.com", displayName = "Conta 3"),
            ClaudeTokens(accessToken = "t3", refreshToken = "r3", expiresAtMs = 5_000_000L),
        )

        keys.findCalls.set(0)
        val adapter = ClaudeAdapter(vault = keystoreVault, http = OkHttpClient())
        adapter.reload()

        assertEquals(1, keys.findCalls.get())
        assertEquals(3, adapter.accounts.value.size)
        assertTrue(adapter.accounts.value.all { it.status == AccountStatus.Ready })
        assertTrue(adapter.accounts.value.all { Capability.Cancel in it.capabilities })
    }

    private fun extractState(authUrl: String): String = URI(authUrl).rawQuery.split("&")
        .first { it.startsWith("state=") }
        .substringAfter("state=")
        .let { URLDecoder.decode(it, "UTF-8") }

    private fun findFreePort(): Int = ServerSocket(0).use { it.localPort }

    private class CountingClaudeVaultKeys : VaultKeys {
        val findCalls = AtomicInteger(0)
        private var key: SecretKey? = null

        override fun find(): SecretKey? {
            findCalls.incrementAndGet()
            return key
        }

        override fun findOrCreate(): SecretKey =
            key ?: KeyGenerator.getInstance("AES").apply { init(256) }.generateKey().also { key = it }
    }

    private class InMemoryClaudeVault : ClaudeVault {
        private val store = linkedMapOf<String, Pair<ClaudeAccount, ClaudeTokens>>()

        override suspend fun accounts(): List<ClaudeAccount> = synchronized(store) {
            store.values.map { it.first }
        }

        override suspend fun load(accountId: String): ClaudeTokens? = synchronized(store) {
            store[accountId]?.second
        }

        override suspend fun loadAll(): List<Pair<ClaudeAccount, ClaudeTokens?>> = synchronized(store) {
            store.values.map { it.first to it.second }
        }

        override suspend fun save(account: ClaudeAccount, tokens: ClaudeTokens) {
            synchronized(store) {
                store[account.id] = account to tokens
            }
        }

        override suspend fun delete(accountId: String) {
            synchronized(store) {
                store.remove(accountId)
            }
        }
    }
}
