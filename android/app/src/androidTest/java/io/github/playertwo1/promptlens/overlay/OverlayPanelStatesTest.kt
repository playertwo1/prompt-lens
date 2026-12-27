package io.github.playertwo1.promptlens.overlay

import android.content.ClipboardManager
import android.content.res.Configuration
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.wrapContentHeight
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import io.github.playertwo1.promptlens.PromptLensApp
import io.github.playertwo1.promptlens.resetSimulatedAgentState
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.editor.Attachment
import io.github.playertwo1.promptlens.editor.AttachmentKind
import io.github.playertwo1.promptlens.editor.EditorNotice
import io.github.playertwo1.promptlens.editor.EditorSession
import io.github.playertwo1.promptlens.editor.ImproveState
import io.github.playertwo1.promptlens.editor.ImprovedText
import io.github.playertwo1.promptlens.editor.NoProviderException
import io.github.playertwo1.promptlens.editor.PreparedPayload
import io.github.playertwo1.promptlens.editor.PromptImprover
import io.github.playertwo1.promptlens.editor.ResultSource
import io.github.playertwo1.promptlens.navigation.LensRoutes
import io.github.playertwo1.promptlens.ui.overlay.OverlayScreen
import io.github.playertwo1.promptlens.ui.theme.PromptLensTheme
import io.github.playertwo1.promptlens.ui.theme.ThemeMode
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.cancel
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import java.util.UUID

/**
 * Expande o painel do balão em cada estado (vazio, texto, anexo, em andamento, pronto, falha e aba Agente).
 * O conteúdo fica num contêiner de altura não limitada, como a janela WRAP_CONTENT do balão: o painel tem
 * de se limitar sozinho, sem rolagem com altura infinita.
 */
@RunWith(AndroidJUnit4::class)
class OverlayPanelStatesTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val context get() = InstrumentationRegistry.getInstrumentation().targetContext
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private val openedRoutes = mutableListOf<String>()
    private lateinit var controller: OverlayWindowController

    @Before
    fun createController() {
        resetSimulatedAgentState()
        openedRoutes.clear()
        controller = OverlayWindowController(context.applicationContext, OverlayPrefs(context)) { route ->
            openedRoutes += route
        }
    }

    @After
    fun cancelWork() {
        scope.cancel()
    }

    @Test
    fun emptyDraftExpands() {
        val session = session(DoneImprover)
        showPanel(session)
        expand()
        assertTabsVisible()
    }

    @Test
    fun draftWithTextExpands() {
        val session = session(DoneImprover)
        session.updateText("Corrija a busca que perde os filtros")
        showPanel(session)
        expand()
        composeRule.onNodeWithText(str(R.string.action_improve)).assertIsDisplayed()
    }

    @Test
    fun draftWithAttachmentExpands() {
        val session = session(DoneImprover)
        session.updateText("Revise este arquivo")
        session.addAttachment(Attachment(UUID.randomUUID().toString(), "Search.kt", AttachmentKind.File, "fun busca() = 1"))
        showPanel(session)
        expand()
        composeRule.onNodeWithText("Search.kt").assertIsDisplayed()
    }

    @Test
    fun runningImprovementExpands() {
        val session = session(object : PromptImprover {
            override val source = ResultSource.Synthetic
            override suspend fun improve(payload: PreparedPayload): ImprovedText = awaitCancellation()
        })
        session.updateText("Melhore isto")
        session.improve()
        composeRule.waitUntil(timeoutMillis = 5_000) { session.state.value.operation is ImproveState.Running }
        showPanel(session)
        expand()
        composeRule.onNodeWithText(str(R.string.overlay_state_running)).assertIsDisplayed()
        composeRule.onNodeWithText("Melhore isto").assertIsDisplayed()
        composeRule.onNodeWithText(str(R.string.running_stage)).assertIsDisplayed()
        composeRule.onNodeWithText(str(R.string.action_cancel)).assertIsDisplayed()
        composeRule.onAllNodesWithText(str(R.string.action_improve)).assertCountEquals(0)
    }

    @Test
    fun runningImprovementCancelsAndRestoresEditor() {
        val session = session(object : PromptImprover {
            override val source = ResultSource.Synthetic
            override suspend fun improve(payload: PreparedPayload): ImprovedText = awaitCancellation()
        })
        session.updateText("Preservar este rascunho")
        session.improve()
        composeRule.waitUntil(timeoutMillis = 5_000) { session.state.value.operation is ImproveState.Running }
        showPanel(session)
        expand()
        composeRule.onNodeWithText(str(R.string.action_cancel)).performClick()
        composeRule.waitUntil(timeoutMillis = 5_000) { session.state.value.operation is ImproveState.Idle }
        composeRule.onNodeWithText(str(R.string.action_improve)).assertIsDisplayed()
        assertEquals("Preservar este rascunho", session.state.value.draft.text)
    }

    @Test
    fun editorNoticesRenderInOverlay() {
        val session = session(DoneImprover)
        session.announce(EditorNotice.StaleResultDiscarded)
        showPanel(session)
        expand()
        composeRule.onNodeWithText(str(R.string.notice_stale_result)).assertIsDisplayed()

        session.announce(EditorNotice.AttachmentsLost)
        composeRule.waitForIdle()
        composeRule.onNodeWithText(str(R.string.notice_attachments_lost)).assertIsDisplayed()
    }

    @Test
    fun modesAndAccountsOpenDirectRoutes() {
        val session = session(DoneImprover)
        showPanel(session)
        expand()
        composeRule.onNodeWithContentDescription(str(R.string.action_modes)).performClick()
        // Abrir o app recolhe o painel; reabre para tocar na conta.
        expand()
        composeRule.onNodeWithText(str(R.string.badge_simulated)).performClick()
        assertEquals(listOf(LensRoutes.MODES, LensRoutes.CONTAS), openedRoutes)
    }

    @Test
    fun compactCopyShowsTransientConfirmationAndWritesClipboard() {
        val session = session(DoneImprover)
        session.updateText("Melhore isto")
        session.improve()
        composeRule.waitUntil(timeoutMillis = 5_000) { session.state.value.operation is ImproveState.Done }
        showPanel(session)
        expand()

        composeRule.onNodeWithText(str(R.string.action_copy)).performClick()
        composeRule.waitUntil(timeoutMillis = 5_000) {
            composeRule.onAllNodesWithText(str(R.string.action_copied)).fetchSemanticsNodes().isNotEmpty()
        }
        val clipboard = context.getSystemService(ClipboardManager::class.java)
        val copiedText = clipboard?.primaryClip?.getItemAt(0)?.coerceToText(context)?.toString().orEmpty()
        assertTrue(copiedText.contains("Preservar os filtros de busca"))

        // Adianta o relógio do teste: a confirmação dura 2 s e o emulador lento não chega lá em 5 s reais.
        composeRule.mainClock.advanceTimeBy(3_000)
        composeRule.waitUntil(timeoutMillis = 5_000) {
            composeRule.onAllNodesWithText(str(R.string.action_copy)).fetchSemanticsNodes().isNotEmpty()
        }
    }

    @Test
    fun overlayChipsRemainVisibleOnNarrowWidthAndLargeFontScale() {
        val session = session(DoneImprover)
        showPanel(session, width = 280.dp, fontScale = 1.5f)
        expand()
        assertTabsVisible()
    }

    @Test
    fun doneImprovementShowsResultInPanel() {
        val session = session(DoneImprover)
        session.updateText("Melhore isto")
        session.improve()
        composeRule.waitUntil(timeoutMillis = 5_000) { session.state.value.operation is ImproveState.Done }
        showPanel(session)
        expand()
        composeRule.onNodeWithText(str(R.string.action_use_result)).assertIsDisplayed()
        composeRule.onNodeWithText(str(R.string.action_copy)).assertIsDisplayed()
        composeRule.onNodeWithText(str(R.string.action_back_to_original)).assertIsDisplayed()
    }

    @Test
    fun failedImprovementExpands() {
        val session = session(object : PromptImprover {
            override val source = ResultSource.Synthetic
            override suspend fun improve(payload: PreparedPayload): ImprovedText = throw NoProviderException()
        })
        session.updateText("Melhore isto")
        session.improve()
        composeRule.waitUntil(timeoutMillis = 5_000) { session.state.value.operation is ImproveState.Failed }
        showPanel(session)
        expand()
        composeRule.onNodeWithText(str(R.string.failure_no_provider)).assertIsDisplayed()
        composeRule.onNodeWithText(str(R.string.action_open_accounts)).assertIsDisplayed().performClick()
        assertTrue(openedRoutes.contains(LensRoutes.CONTAS))
    }

    @Test
    fun agentTabExpands() {
        val session = session(DoneImprover)
        showPanel(session)
        expand()
        composeRule.runOnUiThread { controller.onSelectTab(OverlayTab.Agent) }
        composeRule.waitForIdle()
        composeRule.onNodeWithText(str(R.string.overlay_agent_no_session)).assertIsDisplayed()
    }

    private fun session(improver: PromptImprover): EditorSession =
        EditorSession(scope = scope, improver = improver, payloadDispatcher = Dispatchers.Default)

    private fun showPanel(session: EditorSession, width: Dp = 360.dp, fontScale: Float? = null) {
        composeRule.setContent { PanelHost(session, width = width, fontScale = fontScale) }
        composeRule.runOnUiThread { controller.onConfigurationChanged() }
        composeRule.waitForIdle()
    }

    private fun expand() {
        composeRule.runOnUiThread { controller.onLensTap() }
        composeRule.waitForIdle()
    }

    private fun assertTabsVisible() {
        composeRule.onNodeWithText(str(R.string.overlay_tab_improve)).assertIsDisplayed()
        composeRule.onNodeWithText(str(R.string.overlay_tab_agent)).assertIsDisplayed()
        composeRule.onNodeWithText(str(R.string.overlay_expand_label)).assertIsDisplayed()
    }

    private fun str(id: Int): String = context.getString(id)

    @Composable
    private fun PanelHost(session: EditorSession, width: Dp = 360.dp, fontScale: Float? = null) {
        val baseConfig = LocalConfiguration.current
        val config = if (fontScale != null) {
            Configuration(baseConfig).apply { this.fontScale = fontScale }
        } else {
            baseConfig
        }
        CompositionLocalProvider(LocalConfiguration provides config) {
            PromptLensTheme(mode = ThemeMode.Light) {
                Box(modifier = Modifier.width(width).wrapContentHeight(unbounded = true)) {
                    OverlayScreen(
                        controller = controller,
                        session = session,
                        agents = (context.applicationContext as PromptLensApp).graph.agents,
                    )
                }
            }
        }
    }

    private object DoneImprover : PromptImprover {
        override val source = ResultSource.Synthetic
        override suspend fun improve(payload: PreparedPayload): ImprovedText = ImprovedText(
            "Objetivo\nPreservar os filtros de busca ao voltar.\n\nCritérios de aceite\nDois filtros continuam ativos.",
            source,
        )
    }
}
