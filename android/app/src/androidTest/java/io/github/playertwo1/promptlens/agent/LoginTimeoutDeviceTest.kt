package io.github.playertwo1.promptlens.agent

import androidx.test.core.app.ActivityScenario
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.uiautomator.UiDevice
import io.github.playertwo1.promptlens.MainActivity
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.emptyFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Prova no aparelho do limite do sistema para o login (shortService). Com o login em espera e o app mandado
 * para a tela inicial, o limite encerra a manutenção: o login tem de terminar em Failed(LoginTimedOut), sem
 * crash e sem ANR.
 *
 * Só roda com `-e loginTimeoutProof 1` e com `device_config put activity_manager short_fgs_timeout_duration 10000`,
 * senão o limite padrão (3 min) tornaria a suíte inteira lenta. Sem o argumento, o teste é ignorado.
 */
@RunWith(AndroidJUnit4::class)
class LoginTimeoutDeviceTest {

    /** Adaptador que nunca termina a conexão: o login fica em espera até o limite do sistema. */
    private class WaitingAdapter : AgentAdapter {
        override val providerId: String = "fake"
        override val displayName: String = "Falso"
        override val accounts: StateFlow<List<AgentAccount>> = MutableStateFlow(emptyList<AgentAccount>()).asStateFlow()
        override suspend fun connect(reauth: AccountRef?, openBrowser: (String) -> Unit): ConnectResult = awaitCancellation()
        override suspend fun disconnect(ref: AccountRef): DisconnectResult = DisconnectResult.NotConnected
        override suspend fun models(ref: AccountRef): List<AgentModel> = emptyList()
        override fun send(request: AgentRequest): Flow<AgentEvent> = emptyFlow()
    }

    @Test
    fun systemTimeoutWithTheAppInTheBackgroundEndsTheLoginAsLoginTimedOut() {
        assumeTrue("prova de dispositivo: passe -e loginTimeoutProof 1", InstrumentationRegistry.getArguments().getString("loginTimeoutProof") == "1")
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val context = instrumentation.targetContext
        val device = UiDevice.getInstance(instrumentation)
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        val coordinator = LoginCoordinator(scope, LoginFlow.androidEnvironment(context))
        try {
            // O app precisa estar em primeiro plano para o startForegroundService ser aceito.
            ActivityScenario.launch(MainActivity::class.java).use {
                assertTrue(coordinator.start(WaitingAdapter()))
                assertEquals(LoginState.Waiting("fake", null), coordinator.state.value)
                device.pressHome()
                runBlocking {
                    withTimeout(120_000) { coordinator.state.first { it is LoginState.Failed || it is LoginState.Done } }
                }
            }
            assertEquals(LoginState.Failed("fake", AgentFailure.LoginTimedOut), coordinator.state.value)
            // Parada depois do limite, com o app em segundo plano: não pode enviar startService nem derrubar o processo.
            LoginFlow.androidEnvironment(context).keepAliveStop()
            assertEquals(LoginState.Failed("fake", AgentFailure.LoginTimedOut), coordinator.state.value)
        } finally {
            coordinator.cancel()
            scope.coroutineContext[kotlinx.coroutines.Job]?.cancel()
        }
    }
}
