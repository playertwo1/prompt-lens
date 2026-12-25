package io.github.playertwo1.promptlens.agent.gemini

import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AccountStatus
import io.github.playertwo1.promptlens.agent.AgentEvent
import io.github.playertwo1.promptlens.agent.AgentFailure
import io.github.playertwo1.promptlens.agent.AgentMessage
import io.github.playertwo1.promptlens.agent.AgentRequest
import io.github.playertwo1.promptlens.agent.AgentRole
import io.github.playertwo1.promptlens.agent.ConnectResult
import io.github.playertwo1.promptlens.agent.DisconnectResult
import io.github.playertwo1.promptlens.agent.ModelsResult
import io.github.playertwo1.promptlens.agent.catalog.CatalogCapableAdapter
import io.github.playertwo1.promptlens.agent.catalog.CatalogState
import io.github.playertwo1.promptlens.agent.catalog.ModelCatalog
import io.github.playertwo1.promptlens.agent.loadModels
import java.io.File
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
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
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class GeminiApiAdapterTest {
    @get:Rule
    val temp = TemporaryFolder()

    private lateinit var server: MockWebServer
    private lateinit var vault: FakeGeminiKeyVault
    private lateinit var catalogDir: File
    private lateinit var adapter: GeminiApiAdapter
    private var now = 10_000L

    @Before
    fun setUp() {
        server = MockWebServer().apply { start() }
        vault = FakeGeminiKeyVault()
        catalogDir = File(temp.root, "gemini_catalog")
        adapter = createAdapter()
    }

    private fun createAdapter(ttlMs: Long = ModelCatalog.DEFAULT_TTL_MS): GeminiApiAdapter =
        GeminiApiAdapter(
            vault = vault,
            catalogDir = catalogDir,
            http = OkHttpClient(),
            baseUrl = server.url("/").toString().trimEnd('/'),
            clock = { now },
            catalogTtlMs = ttlMs,
        )

    @After
    fun tearDown() {
        server.shutdown()
    }

    @Test
    fun connectKey_validatesWithHeaderAndFiltersGenerateContentModels() = runBlocking {
        server.enqueue(
            MockResponse().setResponseCode(200).setBody(
                """
                {
                  "models": [
                    {
                      "name": "models/gemini-2.5-pro",
                      "displayName": "Gemini 2.5 Pro",
                      "supportedGenerationMethods": ["generateContent", "countTokens"]
                    },
                    {
                      "name": "models/text-embedding-004",
                      "displayName": "Text Embedding 004",
                      "supportedGenerationMethods": ["embedContent"]
                    }
                  ]
                }
                """.trimIndent(),
            ),
        )

        val result = adapter.connectKey("AIzaSyTestKey123456")
        assertTrue(result is ConnectResult.Connected)
        val connected = (result as ConnectResult.Connected).account
        assertEquals(AccountStatus.Ready, connected.status)
        assertTrue(connected.displayName.endsWith("3456"))

        val recorded = server.takeRequest()
        assertEquals("AIzaSyTestKey123456", recorded.getHeader("x-goog-api-key"))
        assertNull(recorded.requestUrl?.queryParameter("key"))

        server.enqueue(
            MockResponse().setResponseCode(200).setBody(
                """
                {
                  "models": [
                    {
                      "name": "models/gemini-2.5-pro",
                      "displayName": "Gemini 2.5 Pro",
                      "supportedGenerationMethods": ["generateContent"]
                    }
                  ]
                }
                """.trimIndent(),
            ),
        )
        val models = loadModels(adapter, connected.ref)
        assertTrue(models is ModelsResult.Loaded)
        val loaded = (models as ModelsResult.Loaded).models
        assertEquals(1, loaded.size)
        assertEquals("gemini-2.5-pro", loaded[0].id)
        assertEquals("Gemini 2.5 Pro", loaded[0].name)
    }

    @Test
    fun connectKey_invalidApiKeyReturnsReauthRequired() = runBlocking {
        server.enqueue(
            MockResponse().setResponseCode(400).setBody(
                """{"error":{"code":400,"message":"API key not valid. Please pass a valid API key."}}""",
            ),
        )
        val result = adapter.connectKey("AIzaSyInvalidKey9999")
        assertEquals(ConnectResult.Failed(AgentFailure.ReauthRequired), result)
        assertTrue(adapter.accounts.value.isEmpty())
    }

    @Test
    fun send_streamsSseDeltasAndCompletes() = runBlocking {
        server.enqueue(
            MockResponse().setResponseCode(200).setBody(
                """{"models":[{"name":"models/gemini-2.5-flash","displayName":"Gemini 2.5 Flash","supportedGenerationMethods":["generateContent"]}]}""",
            ),
        )
        val account = (adapter.connectKey("AIzaSyStreamKey1234") as ConnectResult.Connected).account

        server.enqueue(
            MockResponse()
                .setResponseCode(200)
                .setHeader("Content-Type", "text/event-stream")
                .setBody(
                    "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Olá \"}]}}]}\n\n" +
                        "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"mundo!\"}]},\"finishReason\":\"STOP\"}]}\n\n",
                ),
        )

        val events = adapter.send(
            AgentRequest(
                requestId = "req-1",
                sessionId = "sess-1",
                account = account.ref,
                model = "gemini-2.5-flash",
                system = "Seja direto.",
                history = listOf(AgentMessage(AgentRole.User, "Diga oi")),
                effort = null,
            ),
        ).toList()

        assertEquals(
            listOf(
                AgentEvent.Started,
                AgentEvent.Delta("Olá "),
                AgentEvent.Delta("mundo!"),
                AgentEvent.Completed("Olá mundo!"),
            ),
            events,
        )

        server.takeRequest() // models
        val genReq = server.takeRequest()
        assertEquals("/v1beta/models/gemini-2.5-flash:streamGenerateContent?alt=sse", genReq.path)
        assertEquals("AIzaSyStreamKey1234", genReq.getHeader("x-goog-api-key"))
        val body = genReq.body.readUtf8()
        assertTrue(body.contains("systemInstruction"))
        assertTrue(body.contains("Seja direto."))
    }

    @Test
    fun disconnect_removesAccountAndKey() = runBlocking {
        server.enqueue(MockResponse().setResponseCode(200).setBody("""{"models":[]}"""))
        val account = (adapter.connectKey("AIzaSyRemoveMe12345") as ConnectResult.Connected).account
        assertEquals(1, adapter.accounts.value.size)

        val res = adapter.disconnect(account.ref)
        assertEquals(DisconnectResult.LocalOnly, res)
        assertTrue(adapter.accounts.value.isEmpty())
        assertNull(vault.key(account.ref.accountId))
        assertEquals(CatalogState.Loading, adapter.catalogState(account.ref).value)
        assertTrue(catalogDir.listFiles().orEmpty().isEmpty())
    }

    @Test
    fun catalog_persistsAcrossRestartShowsOfflineNoticeAndBlocksSelectionWhenStale() = runBlocking {
        assertTrue(adapter is CatalogCapableAdapter)
        server.enqueue(
            MockResponse().setResponseCode(200).setBody(
                """
                {
                  "models": [
                    {
                      "name": "models/gemini-2.5-pro",
                      "displayName": "Gemini 2.5 Pro",
                      "supportedGenerationMethods": ["generateContent"]
                    }
                  ],
                  "nextPageToken": "page-2"
                }
                """.trimIndent(),
            ),
        )
        server.enqueue(
            MockResponse().setResponseCode(200).setBody(
                """
                {
                  "models": [
                    {
                      "name": "models/gemini-2.5-flash",
                      "displayName": "Gemini 2.5 Flash",
                      "supportedGenerationMethods": ["generateContent"]
                    },
                    {
                      "name": "models/text-embedding-004",
                      "displayName": "Embedding",
                      "supportedGenerationMethods": ["embedContent"]
                    }
                  ]
                }
                """.trimIndent(),
            ),
        )

        val apiKey = "AIzaSyCatalogPersist12345"
        val account = (adapter.connectKey(apiKey) as ConnectResult.Connected).account
        val firstState = adapter.catalogState(account.ref).value as CatalogState.Loaded
        assertEquals(listOf("gemini-2.5-pro", "gemini-2.5-flash"), firstState.models.map { it.id })
        assertEquals(now, firstState.fetchedAt)
        assertFalse(firstState.stale)

        val req1 = server.takeRequest()
        val req2 = server.takeRequest()
        assertNull(req1.requestUrl?.queryParameter("pageToken"))
        assertEquals("page-2", req2.requestUrl?.queryParameter("pageToken"))

        // API key must never appear in persisted catalog files.
        val files = catalogDir.listFiles().orEmpty()
        assertEquals(1, files.size)
        assertFalse(apiKey in files.single().readText())

        // Simulate app restart while offline after TTL expires.
        server.shutdown()
        now += ModelCatalog.DEFAULT_TTL_MS
        val restarted = createAdapter()
        restarted.restoreAccounts()

        val loadedAfterRestart = restarted.catalogState(account.ref).value as CatalogState.Loaded
        assertTrue(loadedAfterRestart.stale)
        assertEquals(listOf("gemini-2.5-pro", "gemini-2.5-flash"), loadedAfterRestart.models.map { it.id })

        val modelsResult = loadModels(restarted, account.ref)
        assertEquals(ModelsResult.Failed(AgentFailure.Offline), modelsResult)
        val offlineState = restarted.catalogState(account.ref).value as CatalogState.Offline
        assertEquals(listOf("gemini-2.5-pro", "gemini-2.5-flash"), offlineState.cached?.models?.map { it.id })
        assertEquals(true, offlineState.cached?.stale)
    }

    @Test
    fun refreshModels_updatesCatalogAndTimestamp() = runBlocking {
        server.enqueue(
            MockResponse().setResponseCode(200).setBody(
                """{"models":[{"name":"models/gemini-2.5-flash","displayName":"Gemini 2.5 Flash","supportedGenerationMethods":["generateContent"]}]}""",
            ),
        )
        val account = (adapter.connectKey("AIzaSyRefreshKey12345") as ConnectResult.Connected).account
        assertEquals(now, (adapter.catalogState(account.ref).value as CatalogState.Loaded).fetchedAt)

        now += 5_000L
        server.enqueue(
            MockResponse().setResponseCode(200).setBody(
                """{"models":[{"name":"models/gemini-2.5-pro","displayName":"Gemini 2.5 Pro","supportedGenerationMethods":["generateContent"]}]}""",
            ),
        )
        val refreshed = adapter.refreshModels(account.ref) as CatalogState.Loaded
        assertEquals(listOf("gemini-2.5-pro"), refreshed.models.map { it.id })
        assertEquals(now, refreshed.fetchedAt)
        assertFalse(refreshed.stale)
    }

    @Test
    fun send_midStreamSocketDropEmitsOutcomeUnknown() = runBlocking {
        val account = connectAccount("AIzaSyDropKey123456")
        val firstChunk = "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Parcial\"}]}}]}\n\n"
        val secondChunk = "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"" + "x".repeat(256) + "\"}]}}]}\n\n"
        server.enqueue(
            MockResponse()
                .setResponseCode(200)
                .setHeader("Content-Type", "text/event-stream")
                .setBody(firstChunk + secondChunk)
                .setSocketPolicy(SocketPolicy.DISCONNECT_DURING_RESPONSE_BODY),
        )

        val events = adapter.send(sampleRequest(account)).toList()
        assertEquals(
            listOf(
                AgentEvent.Started,
                AgentEvent.Delta("Parcial"),
                AgentEvent.Failed(AgentFailure.OutcomeUnknown),
            ),
            events,
        )
    }

    @Test
    fun send_disconnectAfterRequestEmitsOutcomeUnknownAndUnreachableEmitsOffline() = runBlocking {
        val account = connectAccount("AIzaSyOnceBody12345")
        server.enqueue(
            MockResponse().setSocketPolicy(SocketPolicy.DISCONNECT_AFTER_REQUEST),
        )

        val afterWrite = adapter.send(sampleRequest(account)).toList()
        assertEquals(
            listOf(AgentEvent.Started, AgentEvent.Failed(AgentFailure.OutcomeUnknown)),
            afterWrite,
        )

        server.shutdown()
        val offline = adapter.send(sampleRequest(account)).toList()
        assertEquals(
            listOf(AgentEvent.Started, AgentEvent.Failed(AgentFailure.Offline)),
            offline,
        )
    }

    @Test
    fun send_truncatedEofWithoutFinishReasonEmitsOutcomeUnknown() = runBlocking {
        val account = connectAccount("AIzaSyTruncKey12345")
        server.enqueue(
            MockResponse()
                .setResponseCode(200)
                .setHeader("Content-Type", "text/event-stream")
                .setBody("data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Metade\"}]}}]}\n\n"),
        )

        val events = adapter.send(sampleRequest(account)).toList()
        assertEquals(
            listOf(
                AgentEvent.Started,
                AgentEvent.Delta("Metade"),
                AgentEvent.Failed(AgentFailure.OutcomeUnknown),
            ),
            events,
        )
    }

    @Test
    fun send_blankStopReplyEmitsServiceUnavailable() = runBlocking {
        val account = connectAccount("AIzaSyBlankKey12345")
        server.enqueue(
            MockResponse()
                .setResponseCode(200)
                .setHeader("Content-Type", "text/event-stream")
                .setBody("data: {\"candidates\":[{\"finishReason\":\"STOP\"}]}\n\n"),
        )
        assertEquals(
            listOf(AgentEvent.Started, AgentEvent.Failed(AgentFailure.ServiceUnavailable)),
            adapter.send(sampleRequest(account)).toList(),
        )

        server.enqueue(
            MockResponse()
                .setResponseCode(200)
                .setHeader("Content-Type", "text/event-stream")
                .setBody("data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"   \\n\"}]},\"finishReason\":\"STOP\"}]}\n\n"),
        )
        assertEquals(
            listOf(
                AgentEvent.Started,
                AgentEvent.Delta("   \n"),
                AgentEvent.Failed(AgentFailure.ServiceUnavailable),
            ),
            adapter.send(sampleRequest(account)).toList(),
        )
    }

    @Test
    fun send_trailingStopFrameWithoutNewTextCompletesWithEarlierDeltas() = runBlocking {
        val account = connectAccount("AIzaSyTrailKey12345")
        server.enqueue(
            MockResponse()
                .setResponseCode(200)
                .setHeader("Content-Type", "text/event-stream")
                .setBody(
                    "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Olá \"}]}}]}\n\n" +
                        "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Gemini\"}]}}]}\n\n" +
                        "data: {\"candidates\":[{\"finishReason\":\"STOP\"}]}\n\n",
                ),
        )

        val events = adapter.send(sampleRequest(account)).toList()
        assertEquals(
            listOf(
                AgentEvent.Started,
                AgentEvent.Delta("Olá "),
                AgentEvent.Delta("Gemini"),
                AgentEvent.Completed("Olá Gemini"),
            ),
            events,
        )
    }

    @Test
    fun send_midStreamSseErrorFrameMapsFailureAndStopsStreaming() = runBlocking {
        val account = connectAccount("AIzaSySseErr123456")
        val cases = listOf(
            """{"error":{"code":503,"message":"Overloaded","status":"UNAVAILABLE"}}""" to AgentFailure.ServiceUnavailable,
            """{"error":{"code":429,"message":"Quota exceeded","status":"RESOURCE_EXHAUSTED"}}""" to
                AgentFailure.UsageLimit(retryAfterSec = null, url = GeminiApiAdapter.AI_STUDIO_KEYS_URL),
            """{"error":{"status":"UNAVAILABLE","message":"Temporary outage"}}""" to AgentFailure.ServiceUnavailable,
            """{"error":{"code":400,"message":"Request exceeds context length","status":"INVALID_ARGUMENT"}}""" to
                AgentFailure.RequestTooLarge,
        )
        cases.forEach { (errorJson, expectedFailure) ->
            server.enqueue(
                MockResponse()
                    .setResponseCode(200)
                    .setHeader("Content-Type", "text/event-stream")
                    .setBody(
                        "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Antes\"}]}}]}\n\n" +
                            "data: $errorJson\n\n" +
                            "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Depois\"}]},\"finishReason\":\"STOP\"}]}\n\n",
                    ),
            )
            val events = adapter.send(sampleRequest(account)).toList()
            assertEquals(
                listOf(
                    AgentEvent.Started,
                    AgentEvent.Delta("Antes"),
                    AgentEvent.Failed(expectedFailure),
                ),
                events,
            )
        }
        assertEquals(AccountStatus.Ready, adapter.accounts.value.single().status)

        server.enqueue(
            MockResponse()
                .setResponseCode(200)
                .setHeader("Content-Type", "text/event-stream")
                .setBody(
                    "data: {\"error\":{\"code\":403,\"message\":\"API key not valid\",\"status\":\"PERMISSION_DENIED\"}}\n\n",
                ),
        )
        val authEvents = adapter.send(sampleRequest(account)).toList()
        assertEquals(
            listOf(AgentEvent.Started, AgentEvent.Failed(AgentFailure.ReauthRequired)),
            authEvents,
        )
        assertEquals(AccountStatus.ReauthRequired, adapter.accounts.value.single().status)
    }

    @Test
    fun send_finishReasonsMapToOutputLimitRefusedAndUnexpected() = runBlocking {
        val account = connectAccount("AIzaSyReason123456")
        val cases = listOf(
            "MAX_TOKENS" to AgentFailure.OutputLimit,
            "SAFETY" to AgentFailure.Refused,
            "OTHER" to AgentFailure.Unexpected,
            "MALFORMED_FUNCTION_CALL" to AgentFailure.Unexpected,
        )
        cases.forEach { (reason, expectedFailure) ->
            server.enqueue(
                MockResponse()
                    .setResponseCode(200)
                    .setHeader("Content-Type", "text/event-stream")
                    .setBody(
                        "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Texto\"}]},\"finishReason\":\"$reason\"}]}\n\n",
                    ),
            )
            val events = adapter.send(sampleRequest(account)).toList()
            assertEquals(
                listOf(
                    AgentEvent.Started,
                    AgentEvent.Delta("Texto"),
                    AgentEvent.Failed(expectedFailure),
                ),
                events,
            )
        }
    }

    @Test
    fun send_normalCompletionDoesNotCancelCall() = runBlocking {
        val canceledCount = AtomicInteger(0)
        val observedHttp = OkHttpClient.Builder()
            .eventListener(object : EventListener() {
                override fun canceled(call: Call) {
                    canceledCount.incrementAndGet()
                }
            })
            .build()
        val observedAdapter = GeminiApiAdapter(
            vault = vault,
            catalogDir = catalogDir,
            http = observedHttp,
            baseUrl = server.url("/").toString().trimEnd('/'),
        )
        server.enqueue(MockResponse().setResponseCode(200).setBody("""{"models":[]}"""))
        val account = (observedAdapter.connectKey("AIzaSyNoCancel1234") as ConnectResult.Connected).account.ref

        server.enqueue(
            MockResponse()
                .setResponseCode(200)
                .setHeader("Content-Type", "text/event-stream")
                .setBody(
                    "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"OK\"}]},\"finishReason\":\"STOP\"}]}\n\n",
                ),
        )
        val events = observedAdapter.send(sampleRequest(account)).toList()
        assertEquals(
            listOf(AgentEvent.Started, AgentEvent.Delta("OK"), AgentEvent.Completed("OK")),
            events,
        )
        assertEquals(0, canceledCount.get())
    }

    @Test
    fun send_staleAuthFailureAfterDisconnectAndReconnectKeepsAccountReady() = runBlocking {
        val key = "AIzaSyRaceKey12345"
        val sendArrived = CountDownLatch(1)
        val releaseAuthError = CountDownLatch(1)
        server.dispatcher = object : Dispatcher() {
            override fun dispatch(request: RecordedRequest): MockResponse {
                return if (request.method == "GET") {
                    MockResponse().setResponseCode(200).setBody("""{"models":[]}""")
                } else {
                    sendArrived.countDown()
                    releaseAuthError.await(10, TimeUnit.SECONDS)
                    MockResponse()
                        .setResponseCode(401)
                        .setBody("""{"error":{"code":401,"message":"API key not valid"}}""")
                }
            }
        }
        val account = (adapter.connectKey(key) as ConnectResult.Connected).account.ref

        val staleSend = async(Dispatchers.IO) { adapter.send(sampleRequest(account)).toList() }
        assertTrue(sendArrived.await(10, TimeUnit.SECONDS))

        // Disconnect and immediately reconnect the same key before the old call finishes.
        assertEquals(DisconnectResult.LocalOnly, adapter.disconnect(account))
        val reconnected = adapter.connectKey(key)
        assertTrue(reconnected is ConnectResult.Connected)
        releaseAuthError.countDown()

        val staleEvents = staleSend.await()
        assertTrue(staleEvents.last() is AgentEvent.Failed)
        assertEquals(AccountStatus.Ready, adapter.accounts.value.single().status)
    }

    @Test
    fun send_postRegistrationKeyCheckAbortsWhenDisconnectedBeforeExecute() = runBlocking {
        val key = "AIzaSyPostReg12345"
        val account = connectAccount(key)
        val keyReads = AtomicInteger(0)
        vault.onKeyRead = {
            if (keyReads.incrementAndGet() == 2) {
                // Simulate disconnect removing the key between initial read and post-registration check.
                vault.deleteNow(account.accountId)
            }
        }

        val beforeRequests = server.requestCount
        val events = adapter.send(sampleRequest(account)).toList()
        assertEquals(listOf(AgentEvent.Failed(AgentFailure.ReauthRequired)), events)
        assertEquals(beforeRequests, server.requestCount)
    }

    @Test
    fun fetchModels_coroutineCancellationCancelsHttpCall() = runBlocking {
        val canceled = CountDownLatch(1)
        val arrived = CountDownLatch(1)
        server.dispatcher = object : Dispatcher() {
            override fun dispatch(request: RecordedRequest): MockResponse {
                arrived.countDown()
                return MockResponse().setSocketPolicy(SocketPolicy.NO_RESPONSE)
            }
        }
        val cancelHttp = OkHttpClient.Builder()
            .eventListener(object : EventListener() {
                override fun canceled(call: Call) = canceled.countDown()
            })
            .build()
        val cancelAdapter = GeminiApiAdapter(
            vault = vault,
            catalogDir = catalogDir,
            http = cancelHttp,
            baseUrl = server.url("/").toString().trimEnd('/'),
        )

        val job = launch(Dispatchers.IO) {
            cancelAdapter.connectKey("AIzaSyCancelMod123")
        }
        assertTrue(arrived.await(10, TimeUnit.SECONDS))
        job.cancelAndJoin()
        assertTrue(canceled.await(10, TimeUnit.SECONDS))
    }

    @Test
    fun fetchModels_oversizedResponseReturnsServiceUnavailable() = runBlocking {
        val oversized = "x".repeat(GeminiApiAdapter.MAX_MODELS_RESPONSE_BYTES.toInt() + 1024)
        server.enqueue(MockResponse().setResponseCode(200).setBody(oversized))

        val result = adapter.connectKey("AIzaSyOversize1234")
        assertEquals(ConnectResult.Failed(AgentFailure.ServiceUnavailable), result)
        assertTrue(adapter.accounts.value.isEmpty())
    }

    private suspend fun connectAccount(key: String): AccountRef {
        server.enqueue(MockResponse().setResponseCode(200).setBody("""{"models":[]}"""))
        return (adapter.connectKey(key) as ConnectResult.Connected).account.ref
    }

    private fun sampleRequest(account: AccountRef): AgentRequest = AgentRequest(
        requestId = "req-1",
        sessionId = "sess-1",
        account = account,
        model = "gemini-2.5-flash",
        system = null,
        history = listOf(AgentMessage(AgentRole.User, "Oi")),
        effort = null,
    )

    private class FakeGeminiKeyVault : GeminiKeyVault {
        private val saltBytes = ByteArray(32) { 7 }
        private val entries = LinkedHashMap<String, Pair<GeminiAccount, String>>()

        @Volatile
        var onKeyRead: (() -> Unit)? = null

        override suspend fun accounts(): List<GeminiAccount> = synchronized(entries) {
            entries.values.map { it.first }
        }

        override suspend fun key(accountId: String): String? {
            onKeyRead?.invoke()
            return synchronized(entries) { entries[accountId]?.second }
        }

        override suspend fun salt(): ByteArray = saltBytes

        override suspend fun save(account: GeminiAccount, key: String) {
            synchronized(entries) {
                entries[account.id] = account to key
            }
        }

        override suspend fun delete(accountId: String) {
            deleteNow(accountId)
        }

        fun deleteNow(accountId: String) {
            synchronized(entries) {
                entries.remove(accountId)
            }
        }
    }
}
