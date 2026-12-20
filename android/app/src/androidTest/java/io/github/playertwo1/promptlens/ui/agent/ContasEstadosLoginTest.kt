package io.github.playertwo1.promptlens.ui.agent

import android.graphics.Bitmap
import androidx.activity.ComponentActivity
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.onAllNodesWithText
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import io.github.playertwo1.promptlens.PromptLensApp
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AgentAccount
import io.github.playertwo1.promptlens.agent.AgentAdapter
import io.github.playertwo1.promptlens.agent.AgentEvent
import io.github.playertwo1.promptlens.agent.AgentFailure
import io.github.playertwo1.promptlens.agent.AgentModel
import io.github.playertwo1.promptlens.agent.AgentRequest
import io.github.playertwo1.promptlens.agent.AgentUseCases
import io.github.playertwo1.promptlens.agent.ConnectResult
import io.github.playertwo1.promptlens.agent.DisconnectResult
import io.github.playertwo1.promptlens.agent.LoginCoordinator
import io.github.playertwo1.promptlens.agent.LoginEnvironment
import io.github.playertwo1.promptlens.agent.LoginState
import io.github.playertwo1.promptlens.agent.ModelsUnavailableException
import io.github.playertwo1.promptlens.ui.navigation.DetailFrame
import io.github.playertwo1.promptlens.ui.theme.PromptLensTheme
import io.github.playertwo1.promptlens.ui.theme.ThemeMode
import java.io.File
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.emptyFlow
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Estados de login da tela Contas (A5-26 "aguardando" e "erro"). O login é injetado: um adaptador de teste
 * com o mesmo providerId do Codex, e um [LoginCoordinator] com ambiente falso que não abre navegador.
 * Nunca toca no Conectar do Codex real.
 *
 * As capturas ficam em `getExternalFilesDir(null)` do app de debug; o script de QA as puxa com adb pull.
 */
@RunWith(AndroidJUnit4::class)
class ContasEstadosLoginTest {

    @get:Rule
    val rule = createAndroidComposeRule<ComponentActivity>()

    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val graph get() = (rule.activity.application as PromptLensApp).graph
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    private val coordinator = LoginCoordinator(scope, NoBrowserEnvironment)

    /** Adaptador de teste com o providerId do Codex, sem contas, cujo connect é controlado pelo teste. */
    private class CodexStandIn(
        private val connect: suspend (openBrowser: (String) -> Unit) -> ConnectResult,
    ) : AgentAdapter {
        override val providerId: String = "codex"
        override val displayName: String = "Codex"
        override val accounts: StateFlow<List<AgentAccount>> = MutableStateFlow(emptyList())
        override suspend fun connect(reauth: AccountRef?, openBrowser: (String) -> Unit): ConnectResult =
            connect(openBrowser)
        override suspend fun disconnect(ref: AccountRef): DisconnectResult = DisconnectResult.NotConnected
        override suspend fun models(ref: AccountRef): List<AgentModel> =
            throw ModelsUnavailableException(AgentFailure.Offline)
        override fun send(request: AgentRequest): Flow<AgentEvent> = emptyFlow()
    }

    private object NoBrowserEnvironment : LoginEnvironment {
        override fun openBrowser(url: String): Boolean = true
        override fun keepAliveStart(onTimeout: () -> Unit) = Unit
        override fun keepAliveStop() = Unit
        override fun notifyFinished(success: Boolean) = Unit
    }

    private fun renderContas(standIn: CodexStandIn, restored: Boolean = true) {
        val useCases = AgentUseCases(graph.sessions, graph.agentPreferences, listOf(standIn))
        // Sem restauração, a tela mostra "carregando" (de propósito, em um dos testes).
        if (restored) runBlocking { useCases.restoration.run() }
        rule.setContent {
            PromptLensTheme(mode = ThemeMode.Light) {
                // Mesmo quadro da rota Contas do app (DetailFrame: cabeçalho e coluna com rolagem).
                DetailFrame(
                    title = rule.activity.getString(R.string.contas_title),
                    onBack = {},
                    onOpenSettings = {},
                ) {
                    ContasContent(useCases = useCases, login = coordinator, unavailable = emptyList())
                }
            }
        }
    }

    private fun shownText(text: String): Boolean =
        rule.onAllNodesWithText(text).fetchSemanticsNodes().isNotEmpty()

    /**
     * Captura da própria composição (não do display): o screenshot do sistema pode misturar quadros antigos
     * da janela anterior, o que deixou textos sobrepostos numa primeira tentativa.
     */
    private fun capture(name: String) {
        rule.waitForIdle()
        val bitmap: Bitmap = rule.onRoot().captureToImage().asAndroidBitmap()
        val file = File(instrumentation.targetContext.getExternalFilesDir(null), "$name.png")
        file.outputStream().use { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it) }
        assertTrue("captura não gravada: ${file.name}", file.length() > 0)
    }

    @After
    fun tearDown() {
        coordinator.cancel()
        scope.coroutineContext[kotlinx.coroutines.Job]?.cancel()
    }

    @Test
    fun contasShowsLoadingNotDisconnectedWhileTheSavedAccountsAreStillBeingRead() {
        val standIn = CodexStandIn { awaitCancellation() }
        renderContas(standIn, restored = false)

        rule.waitUntil(timeoutMillis = 5_000) { shownText(str(R.string.contas_loading)) }
        assertTrue("mostrou 'desconectada' antes da restauração", !shownText(str(R.string.contas_status_disconnected)))
    }

    @Test
    fun waitingForTheBrowserShowsTheNoteAndCancelReturnsToIdle() {
        val standIn = CodexStandIn { awaitCancellation() }
        renderContas(standIn)
        assertTrue(coordinator.start(standIn))

        rule.waitUntil(timeoutMillis = 5_000) { shownText(str(R.string.contas_login_waiting)) }
        rule.waitForIdle()
        capture("A5-26-aguardando")

        coordinator.cancel()
        rule.waitUntil(timeoutMillis = 5_000) { coordinator.state.value is LoginState.Idle }
        rule.waitUntil(timeoutMillis = 5_000) { !shownText(str(R.string.contas_login_waiting)) }
    }

    @Test
    fun failedLoginShowsTheReasonAndNothingIsStoredAsConnected() {
        val standIn = CodexStandIn { ConnectResult.Failed(AgentFailure.Offline) }
        renderContas(standIn)
        assertTrue(coordinator.start(standIn))

        rule.waitUntil(timeoutMillis = 5_000) {
            coordinator.state.value is LoginState.Failed && shownText(str(R.string.failure_offline))
        }
        rule.waitForIdle()
        capture("A5-26-erro")
        assertEquals(emptyList<AgentAccount>(), standIn.accounts.value)
    }

    private fun str(id: Int): String = rule.activity.getString(id)
}
