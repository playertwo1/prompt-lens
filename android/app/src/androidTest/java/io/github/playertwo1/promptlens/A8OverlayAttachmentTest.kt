package io.github.playertwo1.promptlens

import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.unit.dp
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AccountStatus
import io.github.playertwo1.promptlens.agent.AgentAccount
import io.github.playertwo1.promptlens.agent.AgentAdapter
import io.github.playertwo1.promptlens.agent.AgentEvent
import io.github.playertwo1.promptlens.agent.AgentModel
import io.github.playertwo1.promptlens.agent.AgentPreferences
import io.github.playertwo1.promptlens.agent.AgentRequest
import io.github.playertwo1.promptlens.agent.AgentUseCases
import io.github.playertwo1.promptlens.agent.Capability
import io.github.playertwo1.promptlens.agent.ConnectResult
import io.github.playertwo1.promptlens.agent.DisconnectResult
import io.github.playertwo1.promptlens.agent.FakeAgent
import io.github.playertwo1.promptlens.agent.MessageState
import io.github.playertwo1.promptlens.agent.SessionStore
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.emptyFlow
import io.github.playertwo1.promptlens.editor.Attachment
import io.github.playertwo1.promptlens.editor.AttachmentKind
import io.github.playertwo1.promptlens.editor.AttachmentReader
import io.github.playertwo1.promptlens.editor.ContentResolverAttachmentSource
import io.github.playertwo1.promptlens.editor.ReadOutcome
import io.github.playertwo1.promptlens.ui.agent.OverlayAgentTab
import io.github.playertwo1.promptlens.ui.theme.PromptLensTheme
import io.github.playertwo1.promptlens.ui.theme.ThemeMode
import java.util.UUID
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Fluxo de anexo na aba Agente do balão (OverlayAgentTab): chip, prévia, confirmação e preservação de rascunho.
 */
@RunWith(AndroidJUnit4::class)
class A8OverlayAttachmentTest {

    @get:Rule
    val rule = createComposeRule()

    private val context get() = InstrumentationRegistry.getInstrumentation().targetContext
    private val graph get() = (context.applicationContext as PromptLensApp).graph

    private fun str(id: Int, vararg args: Any): String = context.getString(id, *args)

    @Before
    fun reset() {
        TestAttachmentProvider.clear()
        val agent = simulatedAgent()
        agent.clearScripts()
        graph.sessions.sessions.value.forEach { graph.sessions.deleteSession(it.id) }
        runBlocking { agent.connect { } }
    }

    @After
    fun clean() {
        TestAttachmentProvider.clear()
    }

    @Test
    fun bubbleShowsAttachmentChipPreviewAndPreservesDraftOnCancel() {
        val before = simulatedRequests()
        simulatedAgent().enqueue(FakeAgent.Script.success("[Simulado] Balao ok", chunks = 1, delayMs = 5))
        val sessionId = runBlocking { graph.agents.newConversation() }!!

        rule.setContent {
            PromptLensTheme(mode = ThemeMode.Dark) {
                OverlayAgentTab(
                    useCases = graph.agents,
                    onOpenAccounts = {},
                    maxHeight = 420.dp,
                )
            }
        }

        rule.onNode(hasSetTextAction()).performTextInput("rascunho do balao")

        val uri = TestAttachmentProvider.put("b1", "balao.txt", "conteudo_balao_seguro")
        val reader = AttachmentReader(ContentResolverAttachmentSource(context.contentResolver))
        val read = runBlocking { reader.read(uri.toString()) } as ReadOutcome.Ok
        val rev = graph.sessions.sessions.value.first { it.id == sessionId }.draftRevision
        graph.sessions.addDraftAttachment(
            sessionId,
            rev,
            Attachment(UUID.randomUUID().toString(), read.name, AttachmentKind.File, read.text),
        )

        rule.onNode(hasText("balao.txt", substring = true)).assertIsDisplayed()
        assertEquals(before, simulatedRequests())

        rule.onNode(hasText(str(R.string.conversa_send)) and hasClickAction()).clickWhenSettled()
        // A prévia é preparada fora da thread da tela.
        rule.waitUntil(timeoutMillis = 5_000) { rule.onAllNodes(hasText(str(R.string.conversa_preview_title))).fetchSemanticsNodes().isNotEmpty() }
        rule.onNode(hasText(str(R.string.conversa_preview_title))).assertIsDisplayed()
        rule.onNode(hasText("balao.txt", substring = true)).assertIsDisplayed()

        // Cancelar prévia mantém o rascunho e o anexo no balão.
        rule.onNode(hasText(str(R.string.action_cancel)) and hasClickAction()).performClick()
        rule.onNode(hasText("rascunho do balao")).assertIsDisplayed()
        rule.onNode(hasText("balao.txt", substring = true)).assertIsDisplayed()
        assertEquals(before, simulatedRequests())

        // Confirmar envio envia exatamente o conteúdo ao provedor simulado.
        rule.onNode(hasText(str(R.string.conversa_send)) and hasClickAction()).clickWhenSettled()
        rule.onNode(hasText(str(R.string.conversa_preview_confirm)) and hasClickAction()).performClick()
        rule.waitUntil(timeoutMillis = 10_000) {
            graph.sessions.sessions.value.first { it.id == sessionId }.messages.lastOrNull()?.state == MessageState.Completed
        }
        assertEquals(before + 1, simulatedRequests())
        assertTrue(simulatedAgent().receivedRequests.last().history.last().text.contains("conteudo_balao_seguro"))
    }

    @Test
    fun withoutAttachTextCapabilityAttachButtonIsDisabledWithReason() {
        val ref = AccountRef("no-attach", "acc-1")
        val adapter = object : AgentAdapter {
            override val providerId = "no-attach"
            override val displayName = "Sem Anexo"
            override val accounts = MutableStateFlow(
                listOf(
                    AgentAccount(
                        ref = ref,
                        displayName = "Conta",
                        detail = null,
                        capabilities = setOf(Capability.Login, Capability.Conversation),
                        status = AccountStatus.Ready,
                    ),
                ),
            )
            override suspend fun connect(reauth: AccountRef?, openBrowser: (String) -> Unit) = ConnectResult.Cancelled
            override suspend fun disconnect(ref: AccountRef) = DisconnectResult.Disconnected
            override suspend fun models(ref: AccountRef) = listOf(AgentModel("m1", "M1"))
            override fun send(request: AgentRequest) = emptyFlow<AgentEvent>()
        }
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
        val store = SessionStore(scope = scope, adapters = listOf(adapter))
        store.createSession(ref, "m1", "M1")!!
        val useCases = AgentUseCases(store, AgentPreferences(context), listOf(adapter))

        rule.setContent {
            PromptLensTheme(mode = ThemeMode.Dark) {
                OverlayAgentTab(
                    useCases = useCases,
                    onOpenAccounts = {},
                    maxHeight = 420.dp,
                )
            }
        }

        rule.onNodeWithContentDescription(str(R.string.conversa_attach_cd)).assertIsNotEnabled()
        rule.onNode(hasText(str(R.string.conversa_attach_unsupported))).assertIsDisplayed()
    }

    @Test
    fun openingMainActivityCleansUpAbandonedPickerAndEmptySession() {
        val app = androidx.test.platform.app.InstrumentationRegistry.getInstrumentation()
            .targetContext.applicationContext as PromptLensApp
        val sessionId = kotlinx.coroutines.runBlocking { app.graph.agents.newConversation() }!!
        io.github.playertwo1.promptlens.overlay.OverlayGate.markPickerOpened(
            taskId = 999_991,
            sessionId = sessionId,
            deleteIfEmptyOnCancel = true,
        )
        assertTrue(io.github.playertwo1.promptlens.overlay.OverlayGate.pickerVisible.value)

        androidx.test.core.app.ActivityScenario.launch(MainActivity::class.java).use {
            rule.waitUntil(timeoutMillis = 5_000) {
                !io.github.playertwo1.promptlens.overlay.OverlayGate.pickerVisible.value
            }
            assertTrue(app.graph.sessions.sessions.value.none { it.id == sessionId })
        }
    }
}
