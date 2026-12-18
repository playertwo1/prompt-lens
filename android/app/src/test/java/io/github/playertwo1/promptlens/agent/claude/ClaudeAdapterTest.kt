package io.github.playertwo1.promptlens.agent.claude

import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AccountStatus
import io.github.playertwo1.promptlens.agent.AgentEvent
import io.github.playertwo1.promptlens.agent.AgentFailure
import io.github.playertwo1.promptlens.agent.AgentMessage
import io.github.playertwo1.promptlens.agent.AgentRequest
import io.github.playertwo1.promptlens.agent.AgentRole
import io.github.playertwo1.promptlens.agent.ConnectResult
import java.net.HttpURLConnection
import java.net.ServerSocket
import java.net.URI
import java.net.URL
import java.net.URLDecoder
import kotlin.concurrent.thread
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.runBlocking
import okhttp3.OkHttpClient
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test

class ClaudeAdapterTest {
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
    fun `send marks ReauthRequired on HTTP 401`() = runBlocking {
        val account = ClaudeAccount(id = "acc-3", email = "a@b.com", displayName = "A")
        vault.save(account, ClaudeTokens(accessToken = "tok", refreshToken = "ref", expiresAtMs = 5_000_000L))

        server.enqueue(MockResponse().setResponseCode(401))

        val adapter = ClaudeAdapter(
            vault = vault,
            endpoints = ClaudeEndpoints(messagesUrl = server.url("/v1/messages").toString()),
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

        assertEquals(listOf(AgentEvent.Started, AgentEvent.Failed(AgentFailure.ReauthRequired)), events)
        assertEquals(AccountStatus.ReauthRequired, adapter.accounts.value.first().status)
    }

    private fun findFreePort(): Int = ServerSocket(0).use { it.localPort }

    private class InMemoryClaudeVault : ClaudeVault {
        private val store = linkedMapOf<String, Pair<ClaudeAccount, ClaudeTokens>>()

        override suspend fun accounts(): List<ClaudeAccount> = store.values.map { it.first }

        override suspend fun load(accountId: String): ClaudeTokens? = store[accountId]?.second

        override suspend fun save(account: ClaudeAccount, tokens: ClaudeTokens) {
            store[account.id] = account to tokens
        }

        override suspend fun delete(accountId: String) {
            store.remove(accountId)
        }
    }
}
