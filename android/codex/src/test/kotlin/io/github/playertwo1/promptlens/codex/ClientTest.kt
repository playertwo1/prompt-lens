package io.github.playertwo1.promptlens.codex

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import okhttp3.OkHttpClient
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.SocketPolicy
import org.junit.After
import org.junit.Before
import org.junit.Test
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread

class ClientTest {
    private val clock = FakeClock()
    private lateinit var fake: FakeOpenAi
    private lateinit var vault: MemoryVault
    private lateinit var client: CodexClient
    private lateinit var account: CodexAccount
    private val http = OkHttpClient()

    @Before
    fun setUp() {
        fake = FakeOpenAi(clock)
        vault = MemoryVault()
        val login = runBlocking {
            CodexLogin(fake.endpoints(), vault, http, clock).signIn({ url -> thread { Browser.completeLogin(url) } }, 10_000)
        }
        account = assertIs<SignInResult.Success>(login).account
        client = CodexClient(fake.endpoints(), vault, http, clock)
    }

    @After
    fun tearDown() {
        fake.close()
    }

    private fun request(text: String = "PROMPT-SECRET-OLA") = CodexRequest(
        model = "gpt-test-a",
        instructions = "Responda em português.",
        input = listOf(CodexItem.UserText(text)),
    )

    private fun respond(request: CodexRequest): List<CodexEvent> = runBlocking {
        withTimeout(15_000) { client.respond(account.id, request).toList() }
    }

    private fun expireSoon() {
        clock.now += 3_600_000L - 60_000L
    }

    private fun responsesRequests() = fake.requests.filter { it.path == "/v1/responses" }

    private fun body(i: Int): JsonObject = Json.parseToJsonElement(responsesRequests()[i].body).jsonObject

    private val created = FakeOpenAi.event("response.created", """{"type":"response.created","response":{"id":"resp_1"}}""")
    private fun delta(text: String): String {
        val quoted = JsonPrimitive(text).toString()
        return FakeOpenAi.event(
            "response.output_text.delta",
            """{"type":"response.output_text.delta","delta":$quoted}""",
        )
    }
    private val completed = FakeOpenAi.event(
        "response.completed",
        """{"type":"response.completed","response":{"id":"resp_1","usage":{"input_tokens":5,"output_tokens":2,"total_tokens":7}}}""",
    )

    @Test
    fun modelsKeepOnlyVisibleListInServerOrder() {
        val models = runBlocking { client.models(account.id) }
        assertEquals(listOf("gpt-test-a", "gpt-test-b"), models.map { it.slug })
        assertEquals(listOf("Teste A", "Teste B"), models.map { it.displayName })
        assertEquals("Bearer " + fake.issuedAccess.first(), fake.requests.last { it.path == "/v1/models" }.authorization)
    }

    @Test
    fun concurrentExpiredAccessRefreshesOnlyOnce() {
        expireSoon()
        runBlocking {
            coroutineScope {
                repeat(20) { launch(Dispatchers.IO) { client.models(account.id) } }
            }
        }
        assertEquals(1, fake.refreshCalls.get())
    }

    @Test
    fun rotatedRefreshTokenIsSavedBeforeUseAndUsedNextTime() {
        expireSoon()
        runBlocking { client.models(account.id) }
        assertEquals(fake.issuedRefresh.last(), vault.tokensOf(account.id)!!.refresh)

        expireSoon()
        runBlocking { client.models(account.id) }
        assertEquals(2, fake.refreshCalls.get(), "o segundo refresh usa o refresh rotacionado e é aceito")
        assertEquals(fake.issuedRefresh.last(), vault.tokensOf(account.id)!!.refresh)
    }

    @Test
    fun invalidGrantClearsTokensAndRequiresReauth() {
        expireSoon()
        fake.refreshError = "invalid_grant"
        val error = assertFailsWith<CodexException> { runBlocking { client.models(account.id) } }
        assertEquals(CodexError.ReauthRequired, error.error)
        assertEquals(null, vault.tokensOf(account.id))
    }

    @Test
    fun networkErrorOnRefreshKeepsTokens() {
        expireSoon()
        fake.refreshSocketPolicy = SocketPolicy.DISCONNECT_AFTER_REQUEST
        val error = assertFailsWith<CodexException> { runBlocking { client.models(account.id) } }
        assertEquals(CodexError.Network(outcomeUnknown = true), error.error)
        assertTrue(vault.tokensOf(account.id) != null, "erro de rede no refresh não pode apagar tokens")
    }

    @Test
    fun unauthorizedOnceRefreshesAndRetriesOnce() {
        fake.responseScript.add(MockResponse().setResponseCode(401))
        fake.responseScript.add(FakeOpenAi.sseResponse(created, delta("ok"), completed))
        val events = respond(request())

        assertIs<CodexEvent.Completed>(events.last())
        assertEquals(1, fake.refreshCalls.get())
        assertEquals(2, responsesRequests().size)
        assertEquals("Bearer " + fake.issuedAccess.last(), responsesRequests()[1].authorization)
    }

    @Test
    fun unauthorizedTwiceIsReauthRequiredWithoutLoop() {
        fake.responseScript.add(MockResponse().setResponseCode(401))
        fake.responseScript.add(MockResponse().setResponseCode(401))
        val events = respond(request())

        assertEquals(listOf<CodexEvent>(CodexEvent.Failed(CodexError.ReauthRequired)), events)
        assertEquals(1, fake.refreshCalls.get())
        assertEquals(2, responsesRequests().size)
    }

    @Test
    fun rateLimitMapsToUsageLimitWithRetryAfter() {
        fake.responseScript.add(
            MockResponse().setResponseCode(429).addHeader("Retry-After", "7")
                .setBody("""{"error":{"code":"subscription_sharing_usage_limit_exceeded","message":"texto do servidor"}}"""),
        )
        val events = respond(request())
        assertEquals(
            listOf<CodexEvent>(CodexEvent.Failed(CodexError.UsageLimit(7, CodexEndpoints.USAGE_SETTINGS_URL))),
            events,
        )
    }

    @Test
    fun serviceUnavailableMapsWithoutRetry() {
        fake.responseScript.add(MockResponse().setResponseCode(503))
        assertEquals(listOf<CodexEvent>(CodexEvent.Failed(CodexError.ServiceUnavailable)), respond(request()))
        assertEquals(1, responsesRequests().size)
    }

    @Test
    fun forbiddenPlanCodeMapsToPlanUnavailableWithFixedMessage() {
        fake.responseScript.add(
            MockResponse().setResponseCode(403)
                .setBody("""{"error":{"code":"subscription_sharing_user_not_eligible","message":"texto livre"}}"""),
        )
        val event = assertIs<CodexEvent.Failed>(respond(request()).single())
        val plan = assertIs<CodexError.PlanUnavailable>(event.error)
        assertEquals("subscription_sharing_user_not_eligible", plan.code)
        assertTrue(!plan.message.contains("texto livre"))
    }

    @Test
    fun streamCutBeforeCompletedIsNetworkFailureWithUnknownOutcome() {
        fake.responseScript.add(
            FakeOpenAi.sseResponse(created, delta("parcial"))
                .setSocketPolicy(SocketPolicy.DISCONNECT_DURING_RESPONSE_BODY),
        )
        val events = respond(request())
        assertEquals(CodexEvent.Failed(CodexError.Network(outcomeUnknown = true)), events.last())
        assertTrue(events.none { it is CodexEvent.Completed })
    }

    @Test
    fun streamEndingWithoutCompletedIsFailure() {
        fake.responseScript.add(FakeOpenAi.sseResponse(created, delta("sem fim")))
        val events = respond(request())
        assertEquals(CodexEvent.Failed(CodexError.Network(outcomeUnknown = true)), events.last())
    }

    @Test
    fun responseFailedUsageLimitIsMapped() {
        fake.responseScript.add(
            FakeOpenAi.sseResponse(
                FakeOpenAi.event(
                    "response.failed",
                    """{"type":"response.failed","response":{"error":{"code":"subscription_sharing_usage_limit_exceeded","message":"x"}}}""",
                ),
            ),
        )
        assertEquals(
            listOf<CodexEvent>(CodexEvent.Failed(CodexError.UsageLimit(null, CodexEndpoints.USAGE_SETTINGS_URL))),
            respond(request()),
        )
    }

    @Test
    fun incompleteAndUnknownEventsAreHandled() {
        fake.responseScript.add(
            FakeOpenAi.sseResponse(
                FakeOpenAi.event("response.future_event", """{"type":"response.future_event","x":1}"""),
                FakeOpenAi.event("response.incomplete", """{"type":"response.incomplete"}"""),
            ),
        )
        val event = assertIs<CodexEvent.Failed>(respond(request()).single())
        assertIs<CodexError.Protocol>(event.error)
    }

    @Test
    fun cancellingCollectorStopsStreamingWithoutHanging() {
        val big = buildString { repeat(20_000) { append(delta("pedaço $it ")) } }
        fake.responseScript.add(FakeOpenAi.sseResponse(created, big, completed))
        val started = System.nanoTime()
        val first = runBlocking { withTimeout(10_000) { client.respond(account.id, request()).first() } }
        assertIs<CodexEvent.Started>(first)
        assertTrue(TimeUnit.NANOSECONDS.toMillis(System.nanoTime() - started) < 8_000)
    }

    @Test
    fun utf8TextArrivesIntact() {
        fake.responseScript.add(FakeOpenAi.sseResponse(created, delta("é 😀 ção"), completed))
        val deltas = respond(request()).filterIsInstance<CodexEvent.TextDelta>().map { it.text }
        assertEquals(listOf("é 😀 ção"), deltas)
    }

    @Test
    fun functionCallIsEmittedAndCanBeAnsweredInSecondRound() {
        fake.responseScript.add(
            FakeOpenAi.sseResponse(
                created,
                FakeOpenAi.event(
                    "response.output_item.done",
                    """{"type":"response.output_item.done","item":{"type":"function_call","id":"fc_1","call_id":"call_1","name":"ler_nota","namespace":"promptlens","arguments":"{\"id\":1}"}}""",
                ),
                completed,
            ),
        )
        val tool = CodexTool("ler_nota", "Lê uma nota", """{"type":"object","properties":{"id":{"type":"integer"}}}""")
        val first = respond(request().copy(tools = listOf(tool)))
        val call = assertIs<CodexEvent.ToolCall>(first.first { it is CodexEvent.ToolCall }).call
        assertEquals(CodexItem.FunctionCall("call_1", "ler_nota", "{\"id\":1}", namespace = "promptlens", itemId = "fc_1"), call)
        val firstTools = body(0)["tools"]!!.jsonArray
        assertEquals(1, firstTools.size, "tools vão dentro de um único namespace")
        val namespace = firstTools[0].jsonObject
        assertEquals("namespace", namespace["type"]!!.jsonPrimitive.content)
        assertEquals("promptlens", namespace["name"]!!.jsonPrimitive.content)
        val nested = namespace["tools"]!!.jsonArray[0].jsonObject
        assertEquals("function", nested["type"]!!.jsonPrimitive.content)
        assertEquals("ler_nota", nested["name"]!!.jsonPrimitive.content)
        assertEquals(true, nested["strict"]!!.jsonPrimitive.booleanOrNull)

        fake.responseScript.add(FakeOpenAi.sseResponse(created, delta("pronto"), completed))
        val second = CodexRequest(
            model = "gpt-test-a",
            instructions = "Responda em português.",
            input = listOf(
                CodexItem.UserText("PERGUNTA-HISTORICA"),
                CodexItem.AssistantText("RESPOSTA-HISTORICA"),
                call,
                CodexItem.FunctionCallOutput("call_1", "{\"ok\":true}"),
            ),
            tools = listOf(tool),
        )
        assertIs<CodexEvent.Completed>(respond(second).last())

        val input = body(1)["input"]!!.jsonArray
        assertEquals(4, input.size, "histórico reenviado integral")
        assertEquals("PERGUNTA-HISTORICA", input[0].jsonObject["content"]!!.jsonPrimitive.content)
        assertEquals("RESPOSTA-HISTORICA", input[1].jsonObject["content"]!!.jsonPrimitive.content)
        assertEquals("function_call", input[2].jsonObject["type"]!!.jsonPrimitive.content)
        val output = input[3].jsonObject
        assertEquals("function_call_output", output["type"]!!.jsonPrimitive.content)
        assertEquals("call_1", output["call_id"]!!.jsonPrimitive.content)
        assertEquals("promptlens", input[2].jsonObject["namespace"]!!.jsonPrimitive.content, "namespace reenviado no histórico")
        assertEquals("fc_1", input[2].jsonObject["id"]!!.jsonPrimitive.content, "id do item reenviado no histórico")
        assertEquals("{\"ok\":true}", output["output"]!!.jsonPrimitive.content)
    }

    @Test
    fun requestBodyIsExactAndHasNoForbiddenFields() {
        fake.responseScript.add(FakeOpenAi.sseResponse(created, delta("x"), completed))
        respond(request())
        val body = body(0)

        assertEquals(setOf("model", "instructions", "input", "store", "stream"), body.keys)
        assertEquals("gpt-test-a", body["model"]!!.jsonPrimitive.content)
        assertEquals(false, body["store"]!!.jsonPrimitive.booleanOrNull)
        assertEquals(true, body["stream"]!!.jsonPrimitive.booleanOrNull)
        val forbidden = listOf(
            "previous_response_id", "temperature", "max_output_tokens", "top_p", "truncation", "metadata",
            "user", "background", "conversation", "prompt", "safety_identifier", "max_tool_calls",
        )
        assertTrue(forbidden.none { body.containsKey(it) }, "campos proibidos: ${body.keys}")
        val input = body["input"] as JsonArray
        assertEquals(1, input.size)
        assertEquals("PROMPT-SECRET-OLA", input[0].jsonObject["content"]!!.jsonPrimitive.content)
    }

    @Test
    fun postResponsesIsNeverResentAfterConnectionDropped() {
        fake.responseScript.add(MockResponse().setSocketPolicy(SocketPolicy.DISCONNECT_AFTER_REQUEST))
        val events = respond(request())
        assertEquals(listOf<CodexEvent>(CodexEvent.Failed(CodexError.Network(outcomeUnknown = true))), events)
        assertEquals(1, responsesRequests().size, "o pedido com resultado desconhecido não pode ser repetido")
    }

    @Test
    fun respondWithoutSignInFails() {
        val events = runBlocking { client.respond("conta-inexistente", request()).toList() }
        assertEquals(listOf<CodexEvent>(CodexEvent.Failed(CodexError.NotSignedIn)), events)
    }

    @Test
    fun signOutRevokesRefreshTokenAndClearsLocalState() {
        val result = runBlocking { client.signOut(account.id) }
        assertEquals(SignOutResult.Revoked, result)
        assertEquals(1, fake.revokeCalls.get())
        val revoke = fake.requests.last { it.path == "/api/accounts/oauth/revoke" }.body
        assertTrue(revoke.contains("token_type_hint=refresh_token"))
        assertTrue(revoke.contains("client_id=oaiapp_test_client_1"))
        assertEquals(null, vault.tokensOf(account.id))
    }

    @Test
    fun signOutWithNetworkDownStillClearsLocalAndReportsIt() {
        fake.revokeSocketPolicy = SocketPolicy.DISCONNECT_AFTER_REQUEST
        val result = runBlocking { client.signOut(account.id) }
        assertEquals(SignOutResult.LocalOnly(CodexError.Network(outcomeUnknown = true)), result)
        assertEquals(3, fake.revokeCalls.get(), "três tentativas com backoff")
        assertEquals(null, vault.tokensOf(account.id))
    }

    @Test
    fun httpEndpointsAreRejectedOutsideTests() {
        assertFailsWith<IllegalArgumentException> { CodexEndpoints(authorize = "http://127.0.0.1/x") }
        assertFailsWith<IllegalArgumentException> { CodexEndpoints(apiBase = "http://api.example") }
    }
}
