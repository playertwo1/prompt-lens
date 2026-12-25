package io.github.playertwo1.promptlens.agent.anthropic

import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AccountStatus
import io.github.playertwo1.promptlens.agent.AgentEvent
import io.github.playertwo1.promptlens.agent.AgentFailure
import io.github.playertwo1.promptlens.agent.AgentFunction
import io.github.playertwo1.promptlens.agent.AgentMessage
import io.github.playertwo1.promptlens.agent.AgentModel
import io.github.playertwo1.promptlens.agent.AgentRequest
import io.github.playertwo1.promptlens.agent.AgentRole
import io.github.playertwo1.promptlens.agent.ConnectResult
import io.github.playertwo1.promptlens.agent.DisconnectResult
import io.github.playertwo1.promptlens.agent.ModelsResult
import io.github.playertwo1.promptlens.agent.VaultKeys
import io.github.playertwo1.promptlens.agent.catalog.CatalogState
import io.github.playertwo1.promptlens.agent.catalog.ModelCatalog
import io.github.playertwo1.promptlens.agent.loadModels
import java.io.File
import java.util.Collections
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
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
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

private const val KEY_A = "chave-sintetica-segredo-AAAA"
private const val KEY_B = "chave-sintetica-segredo-BBBB"

/** Chave de teste no lugar do AndroidKeyStore. */
private class TestKeys : VaultKeys {
    private var key: SecretKey? = null

    override fun find(): SecretKey? = key

    override fun findOrCreate(): SecretKey =
        key ?: KeyGenerator.getInstance("AES").apply { init(256) }.generateKey().also { key = it }
}

private fun model(id: String, maxTokens: Long? = null, efforts: List<String>? = null): String {
    val capabilities = efforts?.let { levels ->
        val map = listOf("low", "medium", "high", "xhigh", "max")
            .joinToString(",") { """"$it":{"supported":${it in levels}}""" }
        ""","capabilities":{"effort":{"supported":${levels.isNotEmpty()},$map}}"""
    }.orEmpty()
    val limit = maxTokens?.let { ""","max_tokens":$it""" }.orEmpty()
    return """{"type":"model","id":"$id","display_name":"Nome de $id"$limit$capabilities}"""
}

private fun modelsPage(models: List<String>, hasMore: Boolean = false, lastId: String? = null) = MockResponse()
    .setHeader("anthropic-organization-id", "org-sintetica")
    .setBody("""{"data":[${models.joinToString(",")}],"has_more":$hasMore,"last_id":${lastId?.let { "\"$it\"" }}}""")

private fun sse(vararg events: String) = MockResponse()
    .setHeader("Content-Type", "text/event-stream; charset=utf-8")
    .setBody(events.joinToString("") { "event: qualquer\ndata: $it\n\n" })

private fun delta(text: String) =
    """{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"$text"}}"""

private fun stop(reason: String) = """{"type":"message_delta","delta":{"stop_reason":"$reason"}}"""

private const val MESSAGE_STOP = """{"type":"message_stop"}"""

private fun okStream(text: String = "ok") = sse(delta(text), stop("end_turn"), MESSAGE_STOP)

class AnthropicApiAdapterTest {
    @get:Rule
    val temp = TemporaryFolder()

    private val server = MockWebServer()
    private val keys = TestKeys()
    private val seen: MutableList<RecordedRequest> = Collections.synchronizedList(mutableListOf<RecordedRequest>())

    @Volatile
    private var models: (RecordedRequest) -> MockResponse = { modelsPage(listOf(model("modelo-x"))) }

    @Volatile
    private var messages: (RecordedRequest) -> MockResponse = { okStream() }

    private val posts get() = synchronized(seen) { seen.filter { it.method == "POST" } }
    private val gets get() = synchronized(seen) { seen.filter { it.method == "GET" } }

    @Before
    fun setUp() {
        server.dispatcher = object : Dispatcher() {
            override fun dispatch(request: RecordedRequest): MockResponse {
                seen.add(request)
                return if (request.method == "GET") models(request) else messages(request)
            }
        }
        server.start()
    }

    @After
    fun tearDown() {
        runCatching { server.shutdown() }
    }

    private val baseUrl by lazy { server.url("/").toString().trimEnd('/') }

    private fun vault() = KeystoreAnthropicKeyVault(temp.root, keys, Dispatchers.IO)

    private fun adapter(
        http: OkHttpClient = OkHttpClient(),
        clock: () -> Long = { System.currentTimeMillis() },
    ) = AnthropicApiAdapter(vault(), File(temp.root, "catalogo"), http, baseUrl, clock)

    private suspend fun AnthropicApiAdapter.connected(key: String = KEY_A): AccountRef =
        (connectKey(key) as ConnectResult.Connected).account.ref

    private fun request(ref: AccountRef, model: String = "modelo-x", effort: String? = null) = AgentRequest(
        requestId = "r1",
        sessionId = "s1",
        account = ref,
        model = model,
        system = "sistema",
        history = listOf(
            AgentMessage(AgentRole.User, "oi"),
            AgentMessage(AgentRole.Assistant, "olá"),
            AgentMessage(AgentRole.User, "de novo"),
        ),
        effort = effort,
    )

    private suspend fun AnthropicApiAdapter.events(ref: AccountRef, model: String = "modelo-x") =
        send(request(ref, model)).toList()

    private suspend fun AnthropicApiAdapter.failure(ref: AccountRef, model: String = "modelo-x") =
        (events(ref, model).last() as AgentEvent.Failed).failure

    private fun body(request: RecordedRequest): JsonObject =
        Json.parseToJsonElement(request.body.clone().readUtf8()).jsonObject

    @Test
    fun `discovery walks two pages and removes repeated ids keeping order`() = runBlocking {
        models = { request ->
            if (request.requestUrl!!.queryParameter("after_id") == null) {
                modelsPage(listOf(model("modelo-x"), model("modelo-y")), hasMore = true, lastId = "modelo-y")
            } else {
                modelsPage(listOf(model("modelo-y"), model("modelo-z")), lastId = "modelo-z")
            }
        }
        val adapter = adapter()
        val ref = adapter.connected()

        assertEquals(
            listOf("modelo-x", "modelo-y", "modelo-z").map { AgentModel(it, "Nome de $it") },
            adapter.models(ref),
        )
        assertEquals(listOf(null, "modelo-y"), gets.map { it.requestUrl!!.queryParameter("after_id") })
        assertEquals("100", gets.first().requestUrl!!.queryParameter("limit"))
        assertEquals("org-sintetica", ref.organizationId)
    }

    @Test
    fun `empty catalog is a state and nothing is sent`() = runBlocking {
        models = { modelsPage(emptyList()) }
        val adapter = adapter()
        val ref = adapter.connected()

        assertEquals(emptyList<AgentModel>(), adapter.models(ref))
        assertEquals(CatalogState.Empty, adapter.catalogState(ref).value)
        assertEquals(AgentFailure.ModelUnavailable, adapter.failure(ref))
        assertEquals(0, posts.size)
    }

    @Test
    fun `repeated cursor ends with error and the key is not stored`() = runBlocking {
        models = { modelsPage(listOf(model("modelo-x")), hasMore = true, lastId = "modelo-x") }
        val adapter = adapter()

        assertEquals(ConnectResult.Failed(AgentFailure.Unexpected), adapter.connectKey(KEY_A))
        assertEquals(2, gets.size)
        assertTrue(vault().accounts().isEmpty())
    }

    @Test
    fun `page ceiling ends an endless listing`() = runBlocking {
        var page = 0
        models = { page++; modelsPage(listOf(model("modelo-$page")), hasMore = true, lastId = "modelo-$page") }

        assertEquals(ConnectResult.Failed(AgentFailure.Unexpected), adapter().connectKey(KEY_A))
        assertEquals(ModelCatalog.MAX_PAGES, gets.size)
    }

    @Test
    fun `invalid or unverifiable key is not stored`() = runBlocking {
        val adapter = adapter()
        listOf(
            401 to AgentFailure.ReauthRequired,
            403 to AgentFailure.Forbidden("sem permissão"),
            429 to AgentFailure.UsageLimit(null, null),
            529 to AgentFailure.ServiceUnavailable,
        ).forEach { (code, failure) ->
            models = { MockResponse().setResponseCode(code) }
            assertEquals(ConnectResult.Failed(failure), adapter.connectKey(KEY_A))
        }
        // Formato impossível: nem chega à rede (nem à mensagem de exceção do OkHttp).
        val before = gets.size
        assertEquals(ConnectResult.Failed(AgentFailure.ReauthRequired), adapter.connectKey("chave\ncom quebra"))
        assertEquals(ConnectResult.Failed(AgentFailure.ReauthRequired), adapter.connectKey("   "))
        assertEquals(before, gets.size)

        server.shutdown()
        assertEquals(ConnectResult.Failed(AgentFailure.Offline), adapter.connectKey(KEY_A))
        assertTrue(vault().accounts().isEmpty())
        assertTrue(adapter.accounts.value.isEmpty())
    }

    @Test
    fun `two keys are two opaque accounts and reconnecting keeps the id`() = runBlocking {
        val adapter = adapter()
        val first = adapter.connected(KEY_A)
        val second = adapter.connected(KEY_B)

        assertNotEquals(first.accountId, second.accountId)
        assertEquals(listOf("API ····AAAA", "API ····BBBB"), adapter.accounts.value.map { it.displayName })
        assertTrue(Regex("[0-9a-f]{32}").matches(first.accountId))
        assertFalse(first.accountId.contains("chave"))

        assertEquals(first, adapter.connected(KEY_A))
        assertEquals(2, adapter.accounts.value.size)

        assertEquals(DisconnectResult.Disconnected, adapter.disconnect(first))
        assertEquals(DisconnectResult.NotConnected, adapter.disconnect(first))
        assertEquals(listOf(second), adapter.accounts.value.map { it.ref })
        assertEquals(first, adapter.connected(KEY_A))
    }

    @Test
    fun `browser connect is not offered`() = runBlocking {
        var opened = false
        assertEquals(ConnectResult.Failed(AgentFailure.Unexpected), adapter().connect { opened = true })
        assertFalse(opened)
    }

    @Test
    fun `disconnecting during discovery drops the late answer and keeps the other account`() = runBlocking {
        val adapter = adapter()
        val first = adapter.connected(KEY_A)
        val arrived = CountDownLatch(1)
        val release = CountDownLatch(1)
        models = { request ->
            if (request.getHeader("x-api-key") == KEY_A) {
                arrived.countDown()
                release.await(10, TimeUnit.SECONDS)
                modelsPage(listOf(model("modelo-de-a")))
            } else {
                modelsPage(listOf(model("modelo-de-b")))
            }
        }
        val late = async(Dispatchers.IO) { adapter.refreshModels(first) }
        assertTrue(arrived.await(10, TimeUnit.SECONDS))

        val second = adapter.connected(KEY_B)
        adapter.disconnect(first)
        release.countDown()

        assertEquals(CatalogState.Failed(AgentFailure.Unexpected), late.await())
        assertEquals(CatalogState.Loading, adapter.catalogState(first).value)
        assertEquals(listOf("modelo-de-b"), adapter.models(second).map { it.id })
        assertEquals(1, File(temp.root, "catalogo").listFiles()!!.size)
        assertTrue(adapter.supportedEfforts(first, "modelo-x", AgentFunction.Agent).isEmpty())
    }

    @Test
    fun `withdrawn model fails without network and without substitute`() = runBlocking {
        val adapter = adapter()
        val ref = adapter.connected()
        models = { modelsPage(listOf(model("modelo-novo"))) }
        adapter.refreshModels(ref)
        val before = seen.size

        assertEquals(AgentFailure.ModelUnavailable, adapter.failure(ref, "modelo-x"))
        assertEquals(before, seen.size)
    }

    @Test
    fun `404 on send expires the list so it is asked again`() = runBlocking {
        val adapter = adapter()
        val ref = adapter.connected()
        messages = { MockResponse().setResponseCode(404) }
        assertEquals(AgentFailure.ModelUnavailable, adapter.failure(ref))

        models = { modelsPage(listOf(model("modelo-novo"))) }
        assertEquals(listOf("modelo-novo"), adapter.models(ref).map { it.id })
        assertEquals(1, posts.size)
    }

    @Test
    fun `sends exactly the selected id with limits and effort from the catalog`() = runBlocking {
        models = {
            modelsPage(
                listOf(
                    model("modelo-x", maxTokens = 64_000, efforts = listOf("low", "high", "max")),
                    model("modelo-y", maxTokens = 1_000, efforts = emptyList()),
                    model("modelo-z"),
                ),
            )
        }
        val adapter = adapter()
        val ref = adapter.connected()

        assertEquals(listOf("low", "high", "max"), adapter.supportedEfforts(ref, "modelo-x", AgentFunction.Agent))
        assertTrue(adapter.supportedEfforts(ref, "modelo-y", AgentFunction.Agent).isEmpty())
        assertTrue(adapter.supportedEfforts(ref, "modelo-z", AgentFunction.Improve).isEmpty())
        assertTrue(adapter.supportedEfforts(ref, "desconhecido", AgentFunction.Agent).isEmpty())

        adapter.send(request(ref, "modelo-x", effort = "high")).toList()
        adapter.send(request(ref, "modelo-y", effort = "high")).toList()
        adapter.send(request(ref, "modelo-z")).toList()

        val sent = posts.map(::body)
        assertEquals(listOf("modelo-x", "modelo-y", "modelo-z"), sent.map { it.getValue("model").jsonPrimitive.content })
        assertEquals(
            listOf(32_000L, 1_000L, AnthropicApiAdapter.FALLBACK_MAX_TOKENS),
            sent.map { it.getValue("max_tokens").jsonPrimitive.content.toLong() },
        )
        assertEquals("""{"effort":"high"}""", sent[0]["output_config"].toString())
        assertFalse("output_config" in sent[1])
        assertEquals(JsonPrimitive(true), sent[0]["stream"])
        assertEquals("sistema", sent[0].getValue("system").jsonPrimitive.content)
        assertTrue(sent[0]["messages"].toString().contains(""""role":"assistant","content":"olá""""))
        assertEquals("/v1/messages", posts.first().path)
    }

    @Test
    fun `authenticates only with the api key and never poses as the CLI`() = runBlocking {
        val adapter = adapter()
        adapter.events(adapter.connected())

        assertEquals(2, seen.size)
        seen.forEach { request ->
            assertEquals(KEY_A, request.getHeader("x-api-key"))
            assertEquals(AnthropicApiAdapter.ANTHROPIC_VERSION, request.getHeader("anthropic-version"))
            listOf("authorization", "anthropic-beta", "x-anthropic-billing-header", "x-app").forEach {
                assertEquals(it, null, request.getHeader(it))
            }
            assertFalse(request.getHeader("user-agent").orEmpty().contains("claude", ignoreCase = true))
        }
    }

    @Test
    fun `stream split in arbitrary chunks yields the same deltas`() = runBlocking {
        val adapter = adapter()
        val ref = adapter.connected()
        val stream = listOf(
            """{"type":"message_start","message":{"content":[]}}""",
            """{"type":"ping"}""",
            """{"type":"content_block_delta","delta":{"type":"thinking_delta","thinking":"não sai"}}""",
            delta("Ação "),
            """{"type":"evento_novo"}""",
            delta("concluída ✅"),
            stop("end_turn"),
            MESSAGE_STOP,
        ).joinToString("") { ": comentário\r\nevent: x\r\ndata: $it\r\n\r\n" }

        listOf(1, 3, 7, 64, 4096).forEach { size ->
            messages = { MockResponse().setHeader("Content-Type", "text/event-stream").setChunkedBody(stream, size) }
            assertEquals(
                "blocos de $size",
                listOf(
                    AgentEvent.Started,
                    AgentEvent.Delta("Ação "),
                    AgentEvent.Delta("concluída ✅"),
                    AgentEvent.Completed("Ação concluída ✅"),
                ),
                adapter.events(ref),
            )
        }
    }

    @Test
    fun `truncated, refused or interrupted answers never look complete`() = runBlocking {
        val adapter = adapter()
        val ref = adapter.connected()
        val cases = listOf(
            sse(delta("par"), stop("max_tokens"), MESSAGE_STOP) to AgentFailure.OutputLimit,
            sse(delta("par"), stop("model_context_window_exceeded"), MESSAGE_STOP) to AgentFailure.OutputLimit,
            sse(delta("par"), stop("motivo_novo"), MESSAGE_STOP) to AgentFailure.Unexpected,
            sse(delta("par"), stop("refusal"), MESSAGE_STOP) to AgentFailure.Refused,
            sse(delta("par")) to AgentFailure.OutcomeUnknown,
            sse(delta("par"), stop("end_turn")) to AgentFailure.OutcomeUnknown,
        )
        cases.forEach { (response, expected) ->
            messages = { response }
            assertEquals(
                listOf(AgentEvent.Started, AgentEvent.Delta("par"), AgentEvent.Failed(expected)),
                adapter.events(ref),
            )
        }
    }

    @Test
    fun `error in the middle of the stream is typed`() = runBlocking {
        val adapter = adapter()
        val ref = adapter.connected()
        listOf(
            "overloaded_error" to AgentFailure.ServiceUnavailable,
            "api_error" to AgentFailure.ServiceUnavailable,
            "rate_limit_error" to AgentFailure.UsageLimit(null, null),
            "invalid_request_error" to AgentFailure.Unexpected,
        ).forEach { (type, expected) ->
            messages = { sse(delta("par"), """{"type":"error","error":{"type":"$type","message":"x"}}""") }
            assertEquals(type, expected, adapter.failure(ref))
        }
    }

    @Test
    fun `an answer without text is a failure`() = runBlocking {
        val adapter = adapter()
        val ref = adapter.connected()
        messages = { sse(stop("end_turn"), MESSAGE_STOP) }
        assertEquals(AgentFailure.Unexpected, adapter.failure(ref))
    }

    @Test
    fun `rejected key inside the stream asks for reconnection`() = runBlocking {
        val adapter = adapter()
        val ref = adapter.connected()
        messages = { sse("""{"type":"error","error":{"type":"authentication_error","message":"x"}}""") }
        assertEquals(AgentFailure.ReauthRequired, adapter.failure(ref))
        assertEquals(AccountStatus.ReauthRequired, adapter.accounts.value.single().status)
    }

    @Test
    fun `disconnecting cancels only the requests of that account`() = runBlocking {
        val adapter = adapter()
        val first = adapter.connected(KEY_A)
        val second = adapter.connected(KEY_B)
        val arrived = CountDownLatch(2)
        val release = CountDownLatch(1)
        messages = {
            arrived.countDown()
            release.await(10, TimeUnit.SECONDS)
            okStream()
        }
        val leaving = async(Dispatchers.IO) { adapter.failure(first) }
        val staying = async(Dispatchers.IO) { adapter.events(second).last() }
        assertTrue(arrived.await(10, TimeUnit.SECONDS))
        adapter.disconnect(first)
        assertEquals(AgentFailure.OutcomeUnknown, leaving.await())
        release.countDown()
        assertEquals(AgentEvent.Completed("ok"), staying.await())
        assertEquals(listOf(second), adapter.accounts.value.map { it.ref })
    }

    @Test
    fun `a key moved to another organization starts a separate catalog`() = runBlocking {
        val adapter = adapter()
        val before = adapter.connected()
        models = { modelsPage(listOf(model("modelo-novo"))).setHeader("anthropic-organization-id", "org-nova") }
        val after = adapter.connected()
        assertEquals(before.accountId, after.accountId)
        assertEquals("org-nova", after.organizationId)
        assertEquals(listOf(after), adapter.accounts.value.map { it.ref })
        assertEquals(CatalogState.Loading, adapter.catalogState(before).value)
        assertEquals(AgentFailure.ModelUnavailable, adapter.failure(after))
        assertEquals(0, posts.size)
    }

    @Test
    fun `http errors are typed and the POST is never repeated`() = runBlocking {
        val adapter = adapter()
        val ref = adapter.connected()
        val cases = listOf(
            MockResponse().setResponseCode(400) to AgentFailure.Unexpected,
            MockResponse().setResponseCode(403) to AgentFailure.Forbidden("sem permissão"),
            MockResponse().setResponseCode(413) to AgentFailure.RequestTooLarge,
            MockResponse().setResponseCode(408) to AgentFailure.Unexpected,
            MockResponse().setResponseCode(429).setHeader("retry-after", "7") to AgentFailure.UsageLimit(7, null),
            MockResponse().setResponseCode(500) to AgentFailure.ServiceUnavailable,
            MockResponse().setResponseCode(503).setHeader("retry-after", "0") to AgentFailure.ServiceUnavailable,
            MockResponse().setResponseCode(529) to AgentFailure.ServiceUnavailable,
            MockResponse().setResponseCode(307).setHeader("Location", "/outro") to AgentFailure.Unexpected,
            MockResponse().setSocketPolicy(SocketPolicy.DISCONNECT_AFTER_REQUEST) to AgentFailure.OutcomeUnknown,
        )
        cases.forEach { (response, expected) ->
            val before = posts.size
            messages = { response }
            assertEquals(expected, adapter.failure(ref))
            assertEquals("$expected", before + 1, posts.size)
        }
        assertEquals(AccountStatus.Ready, adapter.accounts.value.single().status)

        messages = { MockResponse().setResponseCode(401) }
        assertEquals(AgentFailure.ReauthRequired, adapter.failure(ref))
        assertEquals(AccountStatus.ReauthRequired, adapter.accounts.value.single().status)

        adapter.connected(KEY_A)
        assertEquals(AccountStatus.Ready, adapter.accounts.value.single().status)
    }

    @Test
    fun `without network before sending it is offline, using the cache on disk`() = runBlocking {
        val ref = adapter().connected()
        server.shutdown()
        // Outro adaptador: processo novo, sem conexões abertas.
        val restarted = adapter()
        restarted.restoreAccounts()

        assertEquals(listOf("modelo-x"), restarted.models(ref).map { it.id })
        assertEquals(AgentFailure.Offline, restarted.failure(ref))
    }

    @Test
    fun `expired catalog offline is not offered for a new choice`() = runBlocking {
        var now = 1_000L
        val adapter = adapter(clock = { now })
        val ref = adapter.connected()
        server.shutdown()
        now += ModelCatalog.DEFAULT_TTL_MS

        assertEquals(ModelsResult.Failed(AgentFailure.Offline), loadModels(adapter, ref))
        val state = adapter.catalogState(ref).value as CatalogState.Offline
        assertEquals(listOf("modelo-x"), state.cached!!.models.map { it.id })
    }

    @Test
    fun `missing key asks for reconnection without network`() = runBlocking {
        val adapter = adapter()
        val ref = adapter.connected()
        vault().delete(ref.accountId)
        val before = seen.size

        assertEquals(AgentFailure.ReauthRequired, adapter.failure(ref))
        assertEquals(before, seen.size)
    }

    @Test
    fun `cancelling the flow cancels the http call`() = runBlocking {
        val canceled = CountDownLatch(1)
        val http = OkHttpClient.Builder().eventListener(object : EventListener() {
            override fun canceled(call: Call) = canceled.countDown()
        }).build()
        val adapter = adapter(http)
        val ref = adapter.connected()
        val arrived = CountDownLatch(1)
        messages = {
            arrived.countDown()
            MockResponse().setSocketPolicy(SocketPolicy.NO_RESPONSE)
        }

        val job = launch(Dispatchers.IO) { adapter.send(request(ref)).toList() }
        assertTrue(arrived.await(10, TimeUnit.SECONDS))
        job.cancelAndJoin()

        assertTrue(canceled.await(10, TimeUnit.SECONDS))
    }

    @Test
    fun `the key is absent from files, results, events and toString`() = runBlocking {
        val adapter = adapter()
        val result = adapter.connectKey(KEY_A)
        val ref = (result as ConnectResult.Connected).account.ref
        messages = { MockResponse().setResponseCode(401).setBody("""{"error":{"message":"$KEY_A"}}""") }
        val events = adapter.events(ref)

        val printed = listOf(result, events, adapter, adapter.accounts.value, vault().accounts(), adapter.catalogState(ref).value)
            .joinToString()
        assertFalse(printed.contains("segredo"))
        temp.root.walk().filter { it.isFile }.forEach { file ->
            assertFalse(file.name, file.readBytes().toString(Charsets.ISO_8859_1).contains("segredo"))
        }
        assertTrue(temp.root.walk().any { it.name == "anthropic_vault.bin" })
    }
}
