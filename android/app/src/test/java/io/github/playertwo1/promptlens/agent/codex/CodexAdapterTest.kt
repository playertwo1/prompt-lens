package io.github.playertwo1.promptlens.agent.codex

import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AccountStatus
import io.github.playertwo1.promptlens.agent.AgentEvent
import io.github.playertwo1.promptlens.agent.AgentFailure
import io.github.playertwo1.promptlens.agent.AgentMessage
import io.github.playertwo1.promptlens.agent.AgentRequest
import io.github.playertwo1.promptlens.agent.AgentRole
import io.github.playertwo1.promptlens.agent.ConnectResult
import io.github.playertwo1.promptlens.agent.DisconnectResult
import io.github.playertwo1.promptlens.agent.LoginBrowserUnavailable
import io.github.playertwo1.promptlens.agent.ModelsUnavailableException
import io.github.playertwo1.promptlens.agent.assertEquals
import io.github.playertwo1.promptlens.agent.assertFailsWith
import io.github.playertwo1.promptlens.agent.assertTrue
import io.github.playertwo1.promptlens.codex.CodexAccount
import io.github.playertwo1.promptlens.codex.CodexEndpoints
import io.github.playertwo1.promptlens.codex.CodexError
import io.github.playertwo1.promptlens.codex.CodexTokens
import io.github.playertwo1.promptlens.codex.CodexVault
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.runBlocking
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import okhttp3.mockwebserver.SocketPolicy
import org.junit.After
import org.junit.Before
import org.junit.Test

/** Cofre em memória para os testes do adaptador. Nenhum arquivo, nenhuma chave real. */
internal class MemoryVault : CodexVault {
    private val saved = linkedMapOf<String, CodexAccount>()
    private val tokens = mutableMapOf<String, CodexTokens>()
    private val host = "urn:uuid:11111111-2222-3333-4444-555555555555"

    override suspend fun load(accountId: String): CodexTokens? = tokens[accountId]
    override suspend fun save(account: CodexAccount, tokens: CodexTokens) {
        saved[account.id] = account
        this.tokens[account.id] = tokens
    }
    override suspend fun clearTokens(accountId: String) {
        tokens.remove(accountId)
    }
    override suspend fun remove(accountId: String) {
        saved.remove(accountId)
        tokens.remove(accountId)
    }
    override suspend fun accounts(): List<CodexAccount> = saved.values.toList()
    override suspend fun hostId(): String = host
}

class CodexAdapterTest {
    private lateinit var server: MockWebServer
    private lateinit var vault: MemoryVault
    private lateinit var adapter: CodexAdapter
    private val accountId = "conta-1"
    private val ref = AccountRef(CodexAdapter.PROVIDER_ID, accountId)

    @Before
    fun setUp() {
        server = MockWebServer().apply { start() }
        vault = MemoryVault()
        val base = server.url("/").toString().trimEnd('/')
        val endpoints = CodexEndpoints(
            authorize = "$base/authorize",
            token = "$base/token",
            revocation = "$base/revoke",
            jwks = "$base/jwks",
            issuer = base,
            apiBase = "$base/v1",
            allowInsecureForTests = true,
        )
        adapter = CodexAdapter(vault, endpoints)
    }

    @After
    fun tearDown() {
        server.shutdown()
    }

    private fun tokensValidForAnHour() = CodexTokens(
        access = "acesso-1",
        refresh = "refresh-1",
        idToken = null,
        expiresAtEpochMs = System.currentTimeMillis() + 3_600_000L,
    )

    private fun signedInAccount() = runBlocking {
        vault.save(CodexAccount(accountId, "cliente-1", "Ana", "ana@exemplo.invalido"), tokensValidForAnHour())
        adapter.restoreAccounts()
    }

    private fun request(text: String = "oi") = AgentRequest(
        requestId = "r1",
        sessionId = "s1",
        account = ref,
        model = "modelo-x",
        system = null,
        history = listOf(AgentMessage(AgentRole.User, text)),
        effort = null,
    )

    private fun sse(vararg events: String): MockResponse = MockResponse()
        .setHeader("Content-Type", "text/event-stream")
        .setBody(events.joinToString("") { "data: $it\n\n" })

    private fun statusOf(): AccountStatus? = adapter.accounts.value.firstOrNull { it.ref == ref }?.status

    @Test
    fun restoreMarksAccountWithoutTokensAsReauthRequired() = runBlocking {
        vault.save(CodexAccount(accountId, "cliente-1", null, null), tokensValidForAnHour())
        vault.save(CodexAccount("conta-2", "cliente-2", null, null), tokensValidForAnHour())
        vault.clearTokens("conta-2")

        adapter.restoreAccounts()

        assertEquals(AccountStatus.Ready, adapter.accounts.value.first { it.ref.accountId == accountId }.status)
        assertEquals(AccountStatus.ReauthRequired, adapter.accounts.value.first { it.ref.accountId == "conta-2" }.status)
    }

    @Test
    fun modelsKeepOnlyListVisibleModelsInServerOrder() = runBlocking {
        signedInAccount()
        server.enqueue(
            MockResponse().setHeader("Content-Type", "application/json").setBody(
                """{"models":[{"slug":"m1","display_name":"Modelo 1","visibility":"list"},""" +
                    """{"slug":"oculto","visibility":"hide"},{"slug":"m2","visibility":"list"}]}""",
            ),
        )

        val models = adapter.models(ref)

        assertEquals(listOf("m1", "m2"), models.map { it.id })
        assertEquals("Modelo 1", models.first().name)
    }

    @Test
    fun rateLimitBecomesUsageLimitWithTheSettingsLink() = runBlocking {
        signedInAccount()
        server.enqueue(MockResponse().setResponseCode(429).setHeader("Retry-After", "7").setBody("{}"))

        val error = assertFailsWith<ModelsUnavailableException> { adapter.models(ref) }

        assertEquals(AgentFailure.UsageLimit(7L, "https://chatgpt.com/settings/usage"), error.failure)
    }

    @Test
    fun serverErrorBecomesServiceUnavailable() = runBlocking {
        signedInAccount()
        server.enqueue(MockResponse().setResponseCode(503))

        val error = assertFailsWith<ModelsUnavailableException> { adapter.models(ref) }

        assertEquals(AgentFailure.ServiceUnavailable, error.failure)
    }

    @Test
    fun droppedConnectionOnModelsIsOfflineNotUnknownOutcome() = runBlocking {
        signedInAccount()
        server.enqueue(MockResponse().setSocketPolicy(SocketPolicy.DISCONNECT_AT_START))

        val error = assertFailsWith<ModelsUnavailableException> { adapter.models(ref) }

        assertEquals(AgentFailure.Offline, error.failure)
    }

    @Test
    fun rejectedTokenTwiceAfterRefreshNeedsReauthAndUpdatesTheStatus() = runBlocking {
        signedInAccount()
        // Primeira tentativa 401, refresh aceito, nova tentativa 401 de novo: reautenticação.
        server.enqueue(MockResponse().setResponseCode(401))
        server.enqueue(
            MockResponse().setHeader("Content-Type", "application/json").setBody(
                """{"access_token":"acesso-2","refresh_token":"refresh-2","expires_in":3600}""",
            ),
        )
        server.enqueue(MockResponse().setResponseCode(401))

        val error = assertFailsWith<ModelsUnavailableException> { adapter.models(ref) }

        assertEquals(AgentFailure.ReauthRequired, error.failure)
        assertEquals(AccountStatus.ReauthRequired, statusOf())
    }

    @Test
    fun streamedAnswerEmitsStartedDeltaAndCompleted() = runBlocking {
        signedInAccount()
        server.enqueue(
            sse(
                """{"type":"response.created","response":{"id":"resp_1"}}""",
                """{"type":"response.output_text.delta","delta":"Olá"}""",
                """{"type":"response.completed","response":{"output":[{"type":"message","content":[{"type":"output_text","text":"Olá"}]}]}}""",
            ),
        )

        val events = adapter.send(request()).toList()

        assertEquals(
            listOf<AgentEvent>(AgentEvent.Started, AgentEvent.Delta("Olá"), AgentEvent.Completed("Olá")),
            events,
        )
    }

    @Test
    fun toolCallBecomesAFailureBecauseTheConversationHasNoTools() = runBlocking {
        signedInAccount()
        server.enqueue(
            sse(
                """{"type":"response.created","response":{"id":"resp_2"}}""",
                """{"type":"response.output_item.done","item":{"type":"function_call","call_id":"c1","name":"apagar","arguments":"{}"}}""",
            ),
        )

        val events = adapter.send(request()).toList()

        assertEquals(AgentEvent.Failed(AgentFailure.Unexpected), events.last())
        assertEquals(1, events.count { it is AgentEvent.Failed })
    }

    @Test
    fun streamWithoutCompletedIsOutcomeUnknown() = runBlocking {
        signedInAccount()
        server.enqueue(sse("""{"type":"response.created","response":{"id":"resp_3"}}""", """{"type":"response.output_text.delta","delta":"par"}"""))

        val events = adapter.send(request()).toList()

        assertEquals(AgentEvent.Failed(AgentFailure.OutcomeUnknown), events.last())
    }

    @Test
    fun structuredUsageLimitInTheStreamKeepsTheSettingsLink() = runBlocking {
        signedInAccount()
        server.enqueue(
            sse("""{"type":"response.failed","response":{"error":{"code":"subscription_sharing_usage_limit_exceeded"}}}"""),
        )

        val events = adapter.send(request()).toList()

        assertEquals(
            AgentEvent.Failed(AgentFailure.UsageLimit(null, "https://chatgpt.com/settings/usage")),
            events.single(),
        )
    }

    @Test
    fun rejectedTokenInTheStreamNeedsReauthAndUpdatesTheStatus() = runBlocking {
        signedInAccount()
        server.enqueue(MockResponse().setResponseCode(401))
        server.enqueue(
            MockResponse().setHeader("Content-Type", "application/json").setBody(
                """{"access_token":"acesso-2","refresh_token":"refresh-2","expires_in":3600}""",
            ),
        )
        server.enqueue(MockResponse().setResponseCode(401))

        val events = adapter.send(request()).toList()

        assertEquals(AgentEvent.Failed(AgentFailure.ReauthRequired), events.single())
        assertEquals(AccountStatus.ReauthRequired, statusOf())
    }

    @Test
    fun browserThatCannotOpenFailsTheConnectWithoutWaiting() = runBlocking {
        vault.save(CodexAccount("novo", "cliente-novo", null, null), tokensValidForAnHour())
        val result = adapter.connect(openBrowser = { throw LoginBrowserUnavailable() })

        assertEquals(ConnectResult.Failed(AgentFailure.Unexpected), result)
    }

    @Test
    fun disconnectWithRevocationConfirmedIsDisconnected() = runBlocking {
        signedInAccount()
        server.enqueue(MockResponse().setResponseCode(200))

        assertEquals(DisconnectResult.Disconnected, adapter.disconnect(ref))
        assertTrue(adapter.accounts.value.none { it.ref == ref })
    }

    @Test
    fun disconnectWithRevocationNotConfirmedSaysItWasLocalOnly() = runBlocking {
        signedInAccount()
        repeat(3) { server.enqueue(MockResponse().setResponseCode(500)) }

        assertEquals(DisconnectResult.LocalOnly, adapter.disconnect(ref))
        assertTrue(adapter.accounts.value.none { it.ref == ref })
    }

    @Test
    fun disconnectOfAnUnknownAccountIsNotConnected() = runBlocking {
        assertEquals(DisconnectResult.NotConnected, adapter.disconnect(ref))
    }

    @Test
    fun everyCodexErrorMapsToItsOwnFailure() {
        assertEquals(AgentFailure.ReauthRequired, CodexError.NotSignedIn.toAgentFailure())
        assertEquals(AgentFailure.ReauthRequired, CodexError.ReauthRequired.toAgentFailure())
        assertEquals(AgentFailure.ServiceUnavailable, CodexError.ServiceUnavailable.toAgentFailure())
        assertEquals(AgentFailure.OutcomeUnknown, CodexError.Network(outcomeUnknown = true).toAgentFailure())
        assertEquals(AgentFailure.Offline, CodexError.Network(outcomeUnknown = false).toAgentFailure())
        assertEquals(AgentFailure.Unexpected, CodexError.Protocol("x").toAgentFailure())
        assertEquals(
            AgentFailure.Forbidden("Plano indisponível."),
            CodexError.PlanUnavailable("subscription_sharing_user_not_eligible", "Plano indisponível.").toAgentFailure(),
        )
        assertEquals(
            AgentFailure.UsageLimit(30L, "https://chatgpt.com/settings/usage"),
            CodexError.UsageLimit(30L, "https://chatgpt.com/settings/usage").toAgentFailure(),
        )
    }

    @Test
    fun usageLinkIsDroppedWhenItIsNotHttps() {
        assertEquals(
            AgentFailure.UsageLimit(null, null),
            CodexError.UsageLimit(null, "http://exemplo.invalido/uso").toAgentFailure(),
        )
    }
}
