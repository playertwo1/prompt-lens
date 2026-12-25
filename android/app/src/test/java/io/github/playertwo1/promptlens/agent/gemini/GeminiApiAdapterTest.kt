package io.github.playertwo1.promptlens.agent.gemini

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
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.runBlocking
import okhttp3.OkHttpClient
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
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

    private class FakeGeminiKeyVault : GeminiKeyVault {
        private val saltBytes = ByteArray(32) { 7 }
        private val entries = LinkedHashMap<String, Pair<GeminiAccount, String>>()

        override suspend fun accounts(): List<GeminiAccount> = entries.values.map { it.first }
        override suspend fun key(accountId: String): String? = entries[accountId]?.second
        override suspend fun salt(): ByteArray = saltBytes
        override suspend fun save(account: GeminiAccount, key: String) {
            entries[account.id] = account to key
        }
        override suspend fun delete(accountId: String) {
            entries.remove(accountId)
        }
    }
}
