package io.github.playertwo1.promptlens.agent

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.job
import kotlinx.coroutines.launch
import kotlin.coroutines.cancellation.CancellationException

/** Estado do login pelo navegador, observado pela tela de Contas. Nunca carrega URL, token ou e-mail. */
sealed interface LoginState {
    data object Idle : LoginState

    /** Esperando o retorno do navegador. [reauth] é a conta reautenticada, se houver. */
    data class Waiting(val providerId: String, val reauth: AccountRef?) : LoginState
    data class Failed(val providerId: String, val failure: AgentFailure) : LoginState
    data class Done(val providerId: String) : LoginState
}

/** Efeitos de plataforma do login. A implementação Android fica em [LoginFlow.androidEnvironment]. */
interface LoginEnvironment {
    /** Abre a URL no navegador. Falso se a URL for recusada ou se não houver navegador. */
    fun openBrowser(url: String): Boolean

    /**
     * Mantém o processo ativo durante a espera. [onTimeout] roda se o sistema encerrar essa manutenção.
     * Pode lançar (ex.: o sistema recusa o serviço em primeiro plano); o login então falha sem abrir o navegador.
     */
    fun keepAliveStart(onTimeout: () -> Unit)

    /** Encerra a manutenção. Deve ser seguro mesmo depois de o sistema ter encerrado o serviço. */
    fun keepAliveStop()
    fun notifyFinished(success: Boolean)
}

/**
 * Dono do login por navegador. Vive no grafo do processo, então girar a tela ou sair da tela não cancela
 * um login em andamento. Um login por vez; [cancel] encerra o login pedido pelo usuário.
 *
 * A manutenção do processo (keep-alive) pertence ao [Run] que a iniciou. Só o dono atual ([current]) pode
 * encerrá-la: um login antigo que ainda está preso em uma conexão não derruba a manutenção de um login novo.
 */
class LoginCoordinator(
    private val scope: CoroutineScope,
    private val env: LoginEnvironment,
) {
    private val lock = Any()
    private var current: Run? = null
    private val _state = MutableStateFlow<LoginState>(LoginState.Idle)
    val state: StateFlow<LoginState> = _state.asStateFlow()

    /** Inicia o login. Falso se outro login já está em andamento. */
    fun start(adapter: AgentAdapter, reauth: AccountRef? = null): Boolean = synchronized(lock) {
        if (current != null) return false
        val run = Run(adapter.providerId, reauth)
        current = run
        _state.value = LoginState.Waiting(adapter.providerId, reauth)
        run.job = scope.launch { execute(run, adapter) }
        true
    }

    /** Cancela o login em andamento, se houver. A resposta tardia do navegador é descartada. */
    fun cancel() {
        synchronized(lock) {
            val run = current ?: return
            current = null
            _state.value = LoginState.Idle
            env.keepAliveStop()
            run.job?.cancel()
        }
    }

    private class Run(val providerId: String, val reauth: AccountRef?) {
        var job: Job? = null
    }

    private suspend fun execute(run: Run, adapter: AgentAdapter) {
        val self: Job = currentCoroutineContext().job
        val kept = synchronized(lock) {
            if (current !== run) return // cancelado antes de começar
            try {
                env.keepAliveStart { onKeepAliveTimeout(run, self) }
                true
            } catch (refused: Exception) {
                // O sistema pode recusar o serviço em primeiro plano (ex.: IllegalStateException). Falha limpa.
                current = null
                _state.value = LoginState.Failed(run.providerId, AgentFailure.Unexpected)
                false
            }
        }
        if (!kept) {
            env.notifyFinished(success = false)
            return
        }

        var browserFailed = false
        var outcome: LoginState = LoginState.Idle
        try {
            val result = adapter.connect(
                openBrowser = { url ->
                    if (!env.openBrowser(url)) {
                        browserFailed = true
                        throw LoginBrowserUnavailable()
                    }
                },
                reauth = run.reauth,
            )
            outcome = when {
                browserFailed -> LoginState.Failed(run.providerId, AgentFailure.BrowserUnavailable)
                result is ConnectResult.Connected -> LoginState.Done(run.providerId)
                result is ConnectResult.Failed -> LoginState.Failed(run.providerId, result.failure)
                else -> LoginState.Idle
            }
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (unavailable: LoginBrowserUnavailable) {
            outcome = LoginState.Failed(run.providerId, AgentFailure.BrowserUnavailable)
        } catch (other: Exception) {
            outcome = LoginState.Failed(run.providerId, AgentFailure.Unexpected)
        } finally {
            val owned = synchronized(lock) {
                if (current !== run) {
                    false
                } else {
                    current = null
                    _state.value = outcome
                    env.keepAliveStop()
                    true
                }
            }
            // Login que já foi cancelado ou substituído não gera notificação nem altera o estado.
            if (owned && outcome is LoginState.Done) env.notifyFinished(success = true)
            if (owned && outcome is LoginState.Failed) env.notifyFinished(success = false)
        }
    }

    private fun onKeepAliveTimeout(run: Run, self: Job) {
        val owned = synchronized(lock) {
            if (current !== run) {
                false
            } else {
                current = null
                _state.value = LoginState.Failed(run.providerId, AgentFailure.LoginTimedOut)
                true
            }
        }
        if (owned) env.notifyFinished(success = false)
        self.cancel()
    }
}
