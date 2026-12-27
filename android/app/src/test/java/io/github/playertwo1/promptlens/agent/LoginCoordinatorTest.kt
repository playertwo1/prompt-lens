package io.github.playertwo1.promptlens.agent

import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.emptyFlow
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.withContext
import org.junit.Test
import kotlin.coroutines.cancellation.CancellationException

class LoginCoordinatorTest {
    private val ref = AccountRef("fake", "conta-1")

    /** Ambiente de teste: registra URLs, notificações e paradas do serviço. */
    private class FakeEnv(var browserOk: Boolean = true) : LoginEnvironment {
        val opened = mutableListOf<String>()
        var keepAliveTimeout: (() -> Unit)? = null
        var keepAliveStarts = 0
        var keepAliveStops = 0

        /** Quando não nulo, [keepAliveStart] lança, como o sistema ao recusar o serviço em primeiro plano. */
        var keepAliveFailure: RuntimeException? = null
        val notified = mutableListOf<Boolean>()

        override fun openBrowser(url: String): Boolean {
            opened += url
            return browserOk
        }

        override fun keepAliveStart(onTimeout: () -> Unit) {
            keepAliveFailure?.let { throw it }
            keepAliveStarts++
            keepAliveTimeout = onTimeout
        }

        override fun keepAliveStop() {
            keepAliveStops++
        }

        override fun notifyFinished(success: Boolean) {
            notified += success
        }
    }

    /** Adaptador com comportamento de teste. Registra se o login foi cancelado. */
    private class ScriptedAdapter(
        private val behavior: suspend (reauth: AccountRef?, openBrowser: (String) -> Unit) -> ConnectResult,
    ) : AgentAdapter {
        override val providerId: String = "fake"
        override val displayName: String = "Falso"
        private val _accounts = MutableStateFlow<List<AgentAccount>>(emptyList())
        override val accounts: StateFlow<List<AgentAccount>> = _accounts.asStateFlow()
        var cancelled = false
        val reauths = mutableListOf<AccountRef?>()

        override suspend fun connect(reauth: AccountRef?, openBrowser: (String) -> Unit): ConnectResult {
            reauths += reauth
            return try {
                behavior(reauth, openBrowser)
            } catch (cancelledNow: CancellationException) {
                cancelled = true
                throw cancelledNow
            }
        }

        override suspend fun disconnect(ref: AccountRef): DisconnectResult = DisconnectResult.NotConnected
        override suspend fun models(ref: AccountRef): List<AgentModel> = emptyList()
        override fun send(request: AgentRequest): Flow<AgentEvent> = emptyFlow()
    }

    private fun connected(ref: AccountRef) = ConnectResult.Connected(
        AgentAccount(ref, "Conta", null, setOf(Capability.Conversation), AccountStatus.Ready),
    )

    @Test
    fun successfulLoginGoesFromWaitingToDoneAndNotifies() = runTest {
        val env = FakeEnv()
        val gate = CompletableDeferred<ConnectResult>()
        val adapter = ScriptedAdapter { _, _ -> gate.await() }
        val coordinator = LoginCoordinator(this, env)

        assertTrue(coordinator.start(adapter))
        advanceUntilIdle()
        assertEquals(LoginState.Waiting("fake", null), coordinator.state.value)

        gate.complete(connected(ref))
        advanceUntilIdle()

        assertEquals(LoginState.Done("fake"), coordinator.state.value)
        assertEquals(listOf(true), env.notified)
        assertEquals(1, env.keepAliveStops)
    }

    @Test
    fun browserThatCannotOpenTheUrlFailsAtOnceWithItsOwnMessage() = runTest {
        val env = FakeEnv(browserOk = false)
        // Mesmo comportamento de CodexLogin: converte a RuntimeException do openBrowser em falha.
        val adapter = ScriptedAdapter { _, openBrowser ->
            try {
                openBrowser("https://auth.exemplo.invalido/entrar")
                connected(ref)
            } catch (failure: RuntimeException) {
                ConnectResult.Failed(AgentFailure.Unexpected)
            }
        }
        val coordinator = LoginCoordinator(this, env)

        coordinator.start(adapter)
        advanceUntilIdle()

        assertEquals(LoginState.Failed("fake", AgentFailure.BrowserUnavailable), coordinator.state.value)
        assertEquals(listOf(false), env.notified)
        assertEquals(1, env.opened.size)
    }

    @Test
    fun failedConnectKeepsTheSpecificFailure() = runTest {
        val env = FakeEnv()
        val adapter = ScriptedAdapter { _, _ -> ConnectResult.Failed(AgentFailure.ReauthRequired) }
        val coordinator = LoginCoordinator(this, env)

        coordinator.start(adapter)
        advanceUntilIdle()

        assertEquals(LoginState.Failed("fake", AgentFailure.ReauthRequired), coordinator.state.value)
    }

    @Test
    fun cancelledConnectReturnsToIdleWithoutAMessage() = runTest {
        val env = FakeEnv()
        val adapter = ScriptedAdapter { _, _ -> ConnectResult.Cancelled }
        val coordinator = LoginCoordinator(this, env)

        coordinator.start(adapter)
        advanceUntilIdle()

        assertEquals(LoginState.Idle, coordinator.state.value)
        assertEquals(emptyList<Boolean>(), env.notified)
    }

    @Test
    fun onlyOneLoginRunsAtATime() = runTest {
        val env = FakeEnv()
        val gate = CompletableDeferred<ConnectResult>()
        val adapter = ScriptedAdapter { _, _ -> gate.await() }
        val coordinator = LoginCoordinator(this, env)

        assertTrue(coordinator.start(adapter))
        assertFalse(coordinator.start(adapter))
        advanceUntilIdle()
        gate.complete(ConnectResult.Cancelled)
        advanceUntilIdle()

        assertTrue(coordinator.start(adapter))
    }

    @Test
    fun cancelStopsTheWaitAndReturnsToIdle() = runTest {
        val env = FakeEnv()
        val adapter = ScriptedAdapter { _, _ -> CompletableDeferred<ConnectResult>().await() }
        val coordinator = LoginCoordinator(this, env)

        coordinator.start(adapter)
        advanceUntilIdle()
        coordinator.cancel()
        advanceUntilIdle()

        assertEquals(LoginState.Idle, coordinator.state.value)
        assertTrue(adapter.cancelled)
        assertEquals(1, env.keepAliveStops)
        assertEquals(emptyList<Boolean>(), env.notified)
    }

    @Test
    fun systemTimeoutCancelsTheLoginAndShowsTheTimeoutMessage() = runTest {
        val env = FakeEnv()
        val adapter = ScriptedAdapter { _, _ -> CompletableDeferred<ConnectResult>().await() }
        val coordinator = LoginCoordinator(this, env)

        coordinator.start(adapter)
        advanceUntilIdle()
        env.keepAliveTimeout?.invoke()
        advanceUntilIdle()

        assertEquals(LoginState.Failed("fake", AgentFailure.LoginTimedOut), coordinator.state.value)
        assertTrue(adapter.cancelled)
        assertEquals(listOf(false), env.notified)
    }

    @Test
    fun unexpectedExceptionFromAdapterIsAFailureNotACrash() = runTest {
        val env = FakeEnv()
        val adapter = ScriptedAdapter { _, _ -> throw IllegalStateException("erro interno") }
        val coordinator = LoginCoordinator(this, env)

        coordinator.start(adapter)
        advanceUntilIdle()

        assertEquals(LoginState.Failed("fake", AgentFailure.Unexpected), coordinator.state.value)
    }

    @Test
    fun reauthenticationIsForwardedToTheAdapter() = runTest {
        val env = FakeEnv()
        val adapter = ScriptedAdapter { _, _ -> ConnectResult.Cancelled }
        val coordinator = LoginCoordinator(this, env)

        coordinator.start(adapter, reauth = ref)
        advanceUntilIdle()

        assertEquals(listOf(ref), adapter.reauths)
    }

    @Test
    fun oldLoginFinishingLateDoesNotStopTheNewLoginKeepAlive() = runTest {
        val env = FakeEnv()
        val slowGate = CompletableDeferred<Unit>()
        // Conexão antiga que demora a terminar mesmo depois do cancelamento (não coopera com cancel).
        val slow = ScriptedAdapter { _, _ ->
            withContext(NonCancellable) {
                slowGate.await()
                ConnectResult.Cancelled
            }
        }
        val fresh = ScriptedAdapter { _, _ -> CompletableDeferred<ConnectResult>().await() }
        val coordinator = LoginCoordinator(this, env)

        coordinator.start(slow)
        advanceUntilIdle()
        coordinator.cancel()
        assertTrue(coordinator.start(fresh))
        advanceUntilIdle()

        slowGate.complete(Unit)
        advanceUntilIdle()

        assertEquals(LoginState.Waiting("fake", null), coordinator.state.value)
        assertEquals(2, env.keepAliveStarts)
        assertEquals(1, env.keepAliveStops)
        assertEquals(emptyList<Boolean>(), env.notified)

        // A manutenção do login novo continua valendo: o limite do sistema ainda o encerra.
        env.keepAliveTimeout?.invoke()
        advanceUntilIdle()
        assertEquals(LoginState.Failed("fake", AgentFailure.LoginTimedOut), coordinator.state.value)
        assertEquals(listOf(false), env.notified)
    }

    @Test
    fun keepAliveStartFailureBecomesAFailedLoginAndReleasesTheSlot() = runTest {
        val env = FakeEnv()
        env.keepAliveFailure = IllegalStateException("serviço recusado pelo sistema")
        val adapter = ScriptedAdapter { _, _ -> connected(ref) }
        val coordinator = LoginCoordinator(this, env)

        assertTrue(coordinator.start(adapter))
        advanceUntilIdle()

        assertEquals(LoginState.Failed("fake", AgentFailure.Unexpected), coordinator.state.value)
        assertEquals(listOf(false), env.notified)
        assertTrue(env.opened.isEmpty())
        assertTrue(adapter.reauths.isEmpty())

        env.keepAliveFailure = null
        assertTrue(coordinator.start(adapter))
        advanceUntilIdle()

        assertEquals(LoginState.Done("fake"), coordinator.state.value)
    }

    @Test
    fun loginStateIsIdleAtStart() {
        val coordinator = LoginCoordinator(kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Dispatchers.Unconfined), FakeEnv())
        assertEquals(LoginState.Idle, coordinator.state.value)
    }
}
