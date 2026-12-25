package io.github.playertwo1.promptlens

import android.content.Context
import android.content.ContextWrapper
import android.content.SharedPreferences
import android.graphics.Bitmap
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextInput
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AgentFailure
import io.github.playertwo1.promptlens.agent.AgentPreferences
import io.github.playertwo1.promptlens.agent.AgentUseCases
import io.github.playertwo1.promptlens.agent.ConnectResult
import io.github.playertwo1.promptlens.agent.LoginCoordinator
import io.github.playertwo1.promptlens.agent.LoginFlow
import io.github.playertwo1.promptlens.agent.MessageState
import io.github.playertwo1.promptlens.agent.SessionStore
import io.github.playertwo1.promptlens.agent.anthropic.AnthropicApiAdapter
import io.github.playertwo1.promptlens.agent.anthropic.KeystoreAnthropicKeyVault
import io.github.playertwo1.promptlens.ui.agent.ContasContent
import io.github.playertwo1.promptlens.ui.agent.ConversaContent
import io.github.playertwo1.promptlens.ui.agent.ProviderCatalogContent
import io.github.playertwo1.promptlens.ui.navigation.ConversaFrame
import io.github.playertwo1.promptlens.ui.navigation.DetailFrame
import io.github.playertwo1.promptlens.ui.theme.LensTheme
import io.github.playertwo1.promptlens.ui.theme.PromptLensTheme
import io.github.playertwo1.promptlens.ui.theme.ThemeMode
import java.io.File
import java.util.concurrent.CopyOnWriteArrayList
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.runBlocking
import okhttp3.mockwebserver.Dispatcher
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import okhttp3.mockwebserver.RecordedRequest
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Da chave à conversa (A13) no aparelho, com Keystore, HTTP e arquivos reais. Só o servidor é local, com
 * modelos sintéticos: a prova com a Anthropic de verdade faz parte do CPE5.
 */
@RunWith(AndroidJUnit4::class)
class ClaudeCatalogFlowTest {
    @get:Rule
    val rule = createComposeRule()

    private val context = InstrumentationRegistry.getInstrumentation().targetContext
    private val dir = File(context.cacheDir, "claude-flow-test")
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private val server = MockWebServer()
    private val sent = CopyOnWriteArrayList<JSONObject>()
    @Volatile private var catalog = listOf("teste-a" to "Modelo A", "teste-b" to "Modelo B")
    @Volatile private var accepted = true
    private var now = System.currentTimeMillis()
    private var theme by mutableStateOf(ThemeMode.Dark)
    private var account by mutableStateOf<AccountRef?>(null)
    private var conversation by mutableStateOf<String?>(null)
    private lateinit var adapter: AnthropicApiAdapter
    private lateinit var useCases: AgentUseCases

    @Before
    fun setUp() {
        dir.deleteRecursively()
        dir.mkdirs()
        server.dispatcher = object : Dispatcher() {
            override fun dispatch(request: RecordedRequest): MockResponse {
                if (!accepted || request.getHeader("x-api-key") != KEY) return MockResponse().setResponseCode(401)
                if (request.method == "POST") {
                    sent += JSONObject(request.body.readUtf8())
                    return MockResponse().setHeader("Content-Type", "text/event-stream").setBody(REPLY)
                }
                val data = catalog.joinToString(",") { (id, name) -> """{"type":"model","id":"$id","display_name":"$name"}""" }
                return MockResponse().setBody("""{"data":[$data],"has_more":false,"last_id":null}""")
            }
        }
        server.start()
        val prefs = AgentPreferences(IsolatedPrefs(context))
        adapter = AnthropicApiAdapter(
            vault = KeystoreAnthropicKeyVault(dir),
            catalogDir = File(dir, "catalogo"),
            baseUrl = server.url("/").toString().trimEnd('/'),
            clock = { now },
        )
        useCases = AgentUseCases(SessionStore(scope, listOf(adapter), prefs.paused), prefs, listOf(adapter))
        runBlocking { useCases.restoration.run() }
    }

    @After
    fun tearDown() {
        scope.cancel()
        server.shutdown()
        dir.deleteRecursively()
        context.deleteSharedPreferences("teste_promptlens_agentes")
    }

    private fun str(id: Int, vararg args: Any): String = context.getString(id, *args)

    private fun waitText(text: String) =
        rule.waitUntil(10_000) { rule.onAllNodes(hasText(text, substring = true)).fetchSemanticsNodes().isNotEmpty() }

    private fun shot(name: String) {
        val out = File(context.getExternalFilesDir(null), "qa").apply { mkdirs() }
        listOf(ThemeMode.Dark to "escuro", ThemeMode.Light to "claro").forEach { (mode, label) ->
            rule.runOnIdle { theme = mode }
            rule.waitForIdle()
            File(out, "$name-$label.png").outputStream().use {
                rule.onRoot().captureToImage().asAndroidBitmap().compress(Bitmap.CompressFormat.PNG, 100, it)
            }
        }
    }

    private fun show() {
        val login = LoginCoordinator(scope, LoginFlow.androidEnvironment(context))
        rule.setContent {
            PromptLensTheme(mode = theme) {
                Box(Modifier.fillMaxSize().background(LensTheme.colors.background)) {
                    val open = conversation
                    val ref = account
                    if (open != null) {
                        ConversaFrame(title = str(R.string.area_agentes), onBack = {}, onOpenSettings = {}) {
                            ConversaContent(useCases, open, onOpenAccounts = {})
                        }
                    } else {
                        DetailFrame(title = str(R.string.contas_title), onBack = {}, onOpenSettings = {}) {
                            if (ref == null) {
                                ContasContent(useCases, login, emptyList(), onOpenCatalog = { account = it })
                            } else {
                                ProviderCatalogContent(useCases, ref.providerId, ref.accountId, { account = null }, { conversation = it })
                            }
                        }
                    }
                }
            }
        }
    }

    private fun useKey(key: String) {
        rule.onNode(hasSetTextAction()).performScrollTo().performTextInput(key)
        rule.onNodeWithText(str(R.string.claude_key_use)).performScrollTo().performClick()
    }

    @Test
    fun keyCatalogSelectionConversationAndReplacement() {
        show()
        rule.onNodeWithText(str(R.string.contas_connect)).performScrollTo().performClick()
        shot("A13-chave")
        useKey("sk-ant-recusada-000000000000")
        waitText(str(R.string.claude_key_rejected))
        assertTrue(adapter.accounts.value.isEmpty())

        useKey(KEY)
        waitText("Modelo B")
        rule.onNodeWithText("Modelo A").performScrollTo().performClick()
        rule.onNode(hasText("Modelo A") and hasClickAction()).assertIsSelected()
        waitText(str(R.string.claude_selected_chat))
        assertEquals("teste-a", useCases.conversationChoice().modelId)
        // Melhorar tem a própria escolha.
        rule.onNodeWithText(str(R.string.contas_segment_improve)).performScrollTo().performClick()
        rule.onNodeWithText("Modelo B").performScrollTo().performClick()
        waitText(str(R.string.claude_selected_improve))
        assertEquals("teste-b", useCases.improveChoice().modelId)
        assertEquals("teste-a", useCases.conversationChoice().modelId)
        rule.onNodeWithText(str(R.string.contas_function_agent)).performScrollTo().performClick()

        val ref = account!!
        val session = checkNotNull(useCases.store.createSession(ref, "teste-a", "Modelo A"))
        useCases.store.send(session, "primeira pergunta")
        rule.waitUntil(10_000) { state(session) == MessageState.Completed }
        assertEquals("teste-a", sent.single().getString("model"))

        // O modelo sai do catálogo: a conversa fica, o envio falha sem rede e sem substituto.
        catalog = listOf("teste-b" to "Modelo B")
        rule.onNodeWithText(str(R.string.claude_refresh)).performScrollTo().performClick()
        waitText(str(R.string.claude_replace))
        shot("A13")
        useCases.store.send(session, "segunda pergunta")
        rule.waitUntil(10_000) { state(session) == MessageState.Failed(AgentFailure.ModelUnavailable) }
        assertEquals(1, sent.size)

        rule.onNodeWithText(str(R.string.claude_replace)).performScrollTo().performClick()
        waitText("primeira pergunta")
        rule.onNodeWithText(str(R.string.switch_open)).performClick()
        waitText("Modelo B")
        rule.onAllNodes(hasText("Modelo B") and hasClickAction()).onFirst().performClick()
        rule.onNodeWithText(str(R.string.switch_confirm)).performClick()
        rule.waitUntil(10_000) { useCases.store.sessions.value.single().modelId == "teste-b" }
        useCases.store.send(session, "terceira pergunta")
        rule.waitUntil(10_000) { sent.size == 2 && state(session) == MessageState.Completed }
        assertEquals("teste-b", sent.last().getString("model"))

        // A chave não fica em claro no disco.
        assertFalse(dir.walkTopDown().filter { it.isFile }.any { KEY in it.readText(Charsets.ISO_8859_1) })
    }

    @Test
    fun offlineAndEmptyCatalogsDoNotAllowChoosing() {
        val connected = runBlocking { adapter.connectKey(KEY) }
        account = (connected as ConnectResult.Connected).account.ref
        show()
        waitText("Modelo A")
        catalog = emptyList()
        rule.onNodeWithText(str(R.string.claude_refresh)).performScrollTo().performClick()
        waitText(str(R.string.claude_empty))
        shot("A13-vazio")

        catalog = listOf("teste-a" to "Modelo A")
        rule.onNodeWithText(str(R.string.claude_refresh)).performScrollTo().performClick()
        waitText("Modelo A")
        server.shutdown()
        rule.onNodeWithText(str(R.string.claude_refresh)).performScrollTo().performClick()
        waitText(str(R.string.claude_offline_cached))
        rule.onNode(hasText("Modelo A") and hasText(str(R.string.claude_unconfirmed))).assertIsNotEnabled()
        shot("A13-sem-rede")
    }

    @Test
    fun rejectedKeyBlocksChoosingUntilReconnected() {
        val connected = runBlocking { adapter.connectKey(KEY) } as ConnectResult.Connected
        account = connected.account.ref
        show()
        waitText("Modelo A")
        accepted = false
        val session = checkNotNull(useCases.store.createSession(connected.account.ref, "teste-a", "Modelo A"))
        useCases.store.send(session, "pergunta")
        waitText(str(R.string.failure_reauth))
        rule.onNode(hasText("Modelo A") and hasText(str(R.string.claude_unconfirmed))).assertIsNotEnabled()
    }

    private fun state(id: String): MessageState? =
        useCases.store.sessions.value.first { it.id == id }.messages.lastOrNull()?.state

    private class IsolatedPrefs(base: Context) : ContextWrapper(base) {
        override fun getApplicationContext(): Context = this
        override fun getSharedPreferences(name: String, mode: Int): SharedPreferences = super.getSharedPreferences("teste_$name", mode)
    }

    private companion object {
        const val KEY = "sk-ant-sintetica-0123456789"
        val REPLY = listOf(
            """{"type":"message_start","message":{"id":"m","role":"assistant","content":[]}}""",
            """{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Resposta sintética."}}""",
            """{"type":"message_delta","delta":{"stop_reason":"end_turn"}}""",
            """{"type":"message_stop"}""",
        ).joinToString("") { "event: x\ndata: $it\n\n" }
    }
}
