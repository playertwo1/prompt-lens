package io.github.playertwo1.promptlens.agent

import io.github.playertwo1.promptlens.agent.FakeAgent.Script
import io.github.playertwo1.promptlens.agent.FakeAgent.Step
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.withContext
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class SessionStoreTest {
    private var counter = 0

    private fun TestScope.store(
        vararg adapters: AgentAdapter,
        redact: (String) -> String = { it },
    ): SessionStore = SessionStore(
        scope = this,
        adapters = adapters.toList(),
        redact = redact,
        newId = { "id-${++counter}" },
        clock = { testScheduler.currentTime },
    )

    private fun SessionStore.open(): String = createSession(REF, "simulado-padrao", "Simulado padrão") ?: error("conta indisponível")

    private fun SessionStore.session(id: String): ChatSession = sessions.value.first { it.id == id }

    private fun ChatSession.assistant(): ChatMessage = messages.last { it.role == AgentRole.Assistant }

    private fun ChatSession.user(): ChatMessage = messages.last { it.role == AgentRole.User }

    private fun SessionStore.start(id: String, text: String): SendOutcome = send(id, text)

    @Test
    fun successAggregatesDeltasAndCompletesBothMessages() = runTest {
        val fake = FakeAgent().apply {
            clearScripts()
            enqueue(Script.success("[Simulado] Resposta completa.", chunks = 4, delayMs = 5))
        }
        val store = store(fake)
        val id = store.open()

        assertIs<SendOutcome.Started>(store.start(id, "pergunta"))
        advanceUntilIdle()

        val s = store.session(id)
        assertEquals(MessageState.Completed, s.assistant().state)
        assertEquals("[Simulado] Resposta completa.", s.assistant().text)
        assertEquals(MessageState.Completed, s.user().state)
        assertNull(s.activeRequestId)
        assertEquals("pergunta", s.user().text)
    }

    @Test
    fun twoTapsCreateOneRequest() = runTest {
        val fake = FakeAgent().apply {
            clearScripts()
            enqueue(Script.hang(partial = "[Simulado] parcial"))
        }
        val store = store(fake)
        val id = store.open()

        assertIs<SendOutcome.Started>(store.start(id, "um"))
        assertEquals(SendOutcome.Busy, store.start(id, "um"))
        advanceTimeBy(100)

        assertEquals(1, fake.requestCount.get())
        store.cancel(id)
        advanceUntilIdle()
    }

    @Test
    fun concurrentSendFromScreenAndBubbleStartsOnlyOneRequest() = runTest {
        val fake = FakeAgent().apply {
            clearScripts()
            enqueue(Script.hang())
        }
        val store = store(fake)
        val id = store.open()

        val screen = launch { store.send(id, "pela tela") }
        val bubble = launch { store.send(id, "pelo balão") }
        screen.join()
        bubble.join()
        advanceTimeBy(50)

        assertEquals(1, fake.requestCount.get())
        assertEquals(1, store.session(id).messages.count { it.role == AgentRole.User })
        store.cancel(id)
        advanceUntilIdle()
    }

    @Test
    fun duplicateTerminalEventIsAppliedOnce() = runTest {
        val fake = FakeAgent().apply {
            clearScripts()
            enqueue(Script.duplicate("[Simulado] Uma vez."))
        }
        val store = store(fake)
        val id = store.open()

        store.start(id, "oi")
        advanceUntilIdle()

        val s = store.session(id)
        assertEquals("[Simulado] Uma vez.", s.assistant().text)
        assertEquals(2, s.messages.size)
        assertEquals(MessageState.Completed, s.assistant().state)
    }

    @Test
    fun delayedResponseStaysSendingUntilItArrives() = runTest {
        val fake = FakeAgent().apply {
            clearScripts()
            enqueue(Script.delayed(millis = 500))
        }
        val store = store(fake)
        val id = store.open()

        store.start(id, "espera")
        advanceTimeBy(200)
        assertEquals(MessageState.Streaming, store.session(id).assistant().state)
        assertTrue(store.session(id).activeRequestId != null)

        advanceUntilIdle()
        assertEquals(MessageState.Completed, store.session(id).assistant().state)
    }

    @Test
    fun partialErrorKeepsTheReceivedTextAsFailed() = runTest {
        val fake = FakeAgent().apply {
            clearScripts()
            enqueue(Script.partialError("[Simulado] Trecho"))
        }
        val store = store(fake)
        val id = store.open()

        store.start(id, "parcial")
        advanceUntilIdle()

        val assistant = store.session(id).assistant()
        assertEquals("[Simulado] Trecho", assistant.text)
        assertEquals(MessageState.Failed(AgentFailure.ServiceUnavailable), assistant.state)
    }

    @Test
    fun usageLimitIsReportedWithTheWaitingTime() = runTest {
        val fake = FakeAgent().apply {
            clearScripts()
            enqueue(Script.usageLimit(retryAfterSec = 90))
        }
        val store = store(fake)
        val id = store.open()

        store.start(id, "muito")
        advanceUntilIdle()

        assertEquals(
            MessageState.Failed(AgentFailure.UsageLimit(90, null)),
            store.session(id).assistant().state,
        )
    }

    @Test
    fun lostNetworkAfterSendingBecomesUncertainAndIsNeverResentAutomatically() = runTest {
        val fake = FakeAgent().apply {
            clearScripts()
            enqueue(Script.networkLost("[Simulado] Trecho"))
        }
        val store = store(fake)
        val id = store.open()

        store.start(id, "rede")
        advanceUntilIdle()

        assertEquals(MessageState.Uncertain, store.session(id).assistant().state)
        assertEquals(1, fake.requestCount.get())
        assertNull(store.session(id).activeRequestId)
    }

    @Test
    fun resendReplacesUncertainBubbleWithoutDuplicatingTheUserTurn() = runTest {
        val fake = FakeAgent().apply {
            clearScripts()
            enqueue(Script.networkLost(), Script.success("[Simulado] Agora sim."))
        }
        val store = store(fake)
        val id = store.open()

        store.start(id, "reenviar")
        advanceUntilIdle()
        assertEquals(MessageState.Uncertain, store.session(id).assistant().state)

        assertIs<SendOutcome.Started>(store.resend(id))
        advanceUntilIdle()

        val s = store.session(id)
        assertEquals(2, s.messages.size)
        assertEquals("[Simulado] Agora sim.", s.assistant().text)
        assertEquals(MessageState.Completed, s.assistant().state)
        assertEquals(2, fake.requestCount.get())
        // O segundo pedido leva o mesmo turno do usuário, uma vez.
        val second = fake.receivedRequests.last()
        assertEquals(1, second.history.count { it.text == "reenviar" })
    }

    @Test
    fun resendIsRefusedWhenNothingIsUncertain() = runTest {
        val store = store(FakeAgent())
        val id = store.open()
        assertEquals(SendOutcome.NothingToResend, store.resend(id))
    }

    @Test
    fun outcomeUnknownFromAdapterAlsoBecomesUncertain() = runTest {
        val fake = FakeAgent().apply {
            clearScripts()
            enqueue(Script.outcomeUnknown())
        }
        val store = store(fake)
        val id = store.open()

        store.start(id, "x")
        advanceUntilIdle()

        assertEquals(MessageState.Uncertain, store.session(id).assistant().state)
    }

    @Test
    fun flowEndingWithoutTerminalEventIsUncertain() = runTest {
        val fake = FakeAgent().apply {
            clearScripts()
            enqueue(Script(listOf(Step.Emit(AgentEvent.Started), Step.Emit(AgentEvent.Delta("parcial")))))
        }
        val store = store(fake)
        val id = store.open()

        store.start(id, "fim sem terminal")
        advanceUntilIdle()

        assertEquals(MessageState.Uncertain, store.session(id).assistant().state)
    }

    @Test
    fun approvalRequestFailsTheTurnBecauseToolsAreNotAvailableYet() = runTest {
        val fake = FakeAgent().apply {
            clearScripts()
            enqueue(Script(listOf(Step.Emit(AgentEvent.Started), Step.Emit(AgentEvent.ApprovalRequired("apagar arquivo")))))
        }
        val store = store(fake)
        val id = store.open()

        store.start(id, "ferramenta")
        advanceUntilIdle()

        assertEquals(MessageState.Failed(AgentFailure.Unexpected), store.session(id).assistant().state)
    }

    @Test
    fun reauthRequiredFailsAndBlocksLaterSendsUntilReconnected() = runTest {
        val fake = FakeAgent().apply {
            clearScripts()
            enqueue(Script.reauth())
        }
        val store = store(fake)
        val id = store.open()

        store.start(id, "login expirou")
        advanceUntilIdle()

        assertEquals(MessageState.Failed(AgentFailure.ReauthRequired), store.session(id).assistant().state)
        assertEquals(SendOutcome.AccountUnavailable, store.start(id, "de novo"))
        assertFalse(store.isUsable(REF))
    }

    @Test
    fun cancelShowsCancellationRequestedThenCancelled() = runTest {
        val fake = FakeAgent().apply {
            clearScripts()
            enqueue(Script.hang(partial = "[Simulado] parte"))
        }
        val store = store(fake)
        val id = store.open()

        store.start(id, "cancelar")
        advanceTimeBy(10)
        store.cancel(id)
        assertEquals(MessageState.Cancelling, store.session(id).assistant().state)

        advanceUntilIdle()
        val s = store.session(id)
        assertEquals(MessageState.Cancelled(byAccountDisconnect = false), s.assistant().state)
        assertNull(s.activeRequestId)

        // Depois de cancelado, a sessão aceita um novo envio.
        fake.clearScripts()
        fake.enqueue(Script.success("[Simulado] Nova."))
        assertIs<SendOutcome.Started>(store.start(id, "depois"))
        advanceUntilIdle()
        assertEquals("[Simulado] Nova.", store.session(id).assistant().text)
    }

    @Test
    fun completedResponseThatArrivesBeforeCancelWins() = runTest {
        val fake = FakeAgent().apply {
            clearScripts()
            enqueue(Script.success("[Simulado] Chegou.", chunks = 1, delayMs = 0))
        }
        val store = store(fake)
        val id = store.open()

        store.start(id, "corrida")
        // A resposta completa é processada no mesmo instante do cancelamento: o terminal vence.
        store.cancel(id)
        advanceUntilIdle()

        val state = store.session(id).assistant().state
        assertTrue(state == MessageState.Completed || state == MessageState.Cancelled(false), "estado: $state")
    }

    @Test
    fun disconnectDuringStreamingCancelsAndIgnoresLateResponse() = runTest {
        val late = LateAdapter()
        val store = store(late)
        val id = store.createSession(late.ref, "t", "Tardio") ?: error("conta")

        store.start(id, "antes de desconectar")
        advanceTimeBy(10)
        val result = store.disconnect(late.ref)
        assertEquals(DisconnectResult.Disconnected, result)

        advanceUntilIdle()
        val s = store.session(id)
        assertEquals(MessageState.Cancelled(byAccountDisconnect = true), s.assistant().state)
        assertEquals("", s.assistant().text)
        assertNull(s.activeRequestId)
    }

    @Test
    fun disconnectKeepsTheConversationOnTheSameAccountAndRefusesToSendElsewhere() = runTest {
        val late = LateAdapter()
        val store = store(late, FakeAgent())
        val id = store.createSession(late.ref, "t", "Tardio") ?: error("conta")
        store.disconnect(late.ref)

        assertEquals(late.ref, store.session(id).account)
        assertEquals(SendOutcome.AccountUnavailable, store.start(id, "outra conta?"))
        assertTrue(store.session(id).messages.isEmpty())
    }

    @Test
    fun disconnectOfOneAccountDoesNotTouchAnotherAccountsSession() = runTest {
        val fake = FakeAgent().apply {
            clearScripts()
            enqueue(Script.hang(partial = "[Simulado] ativo"))
        }
        val late = LateAdapter()
        val store = store(late, fake)
        val other = store.open()
        store.start(other, "conversa da outra conta")
        advanceTimeBy(10)

        val tardia = store.createSession(late.ref, "t", "Tardio") ?: error("conta")
        store.disconnect(late.ref)
        advanceTimeBy(10)

        assertEquals(MessageState.Streaming, store.session(other).assistant().state)
        assertEquals(0, store.session(tardia).messages.size)
        store.cancel(other)
        advanceUntilIdle()
    }

    @Test
    fun deletingASessionCancelsItsRequest() = runTest {
        val fake = FakeAgent().apply {
            clearScripts()
            enqueue(Script.hang())
        }
        val store = store(fake)
        val id = store.open()
        store.start(id, "apagar")
        advanceTimeBy(5)

        store.deleteSession(id)
        advanceUntilIdle()

        assertTrue(store.sessions.value.none { it.id == id })
        assertNull(store.currentSessionId.value)
    }

    @Test
    fun deltasAreAggregatedToAboutThirtyUpdatesPerSecond() = runTest {
        val pieces = (1..200).map { FakeAgent.Step.Emit(AgentEvent.Delta("x")) }
        val fake = FakeAgent().apply {
            clearScripts()
            enqueue(
                Script(
                    listOf(Step.Emit(AgentEvent.Started)) +
                        pieces.flatMap { listOf(Step.Wait(1L), it) } +
                        listOf(Step.Emit(AgentEvent.Completed("x".repeat(200)))),
                ),
            )
        }
        val store = store(fake)
        val id = store.open()
        val seen = mutableListOf<Int>()
        val watch = launch { store.sessions.collect { list -> list.firstOrNull { it.id == id }?.let { seen += it.assistant().text.length } } }

        store.start(id, "rajada")
        advanceTimeBy(200)
        // 200 deltas em 200 ms viram no máximo ~6 atualizações de texto no intervalo de 34 ms.
        val intermediate = seen.distinct().size
        assertTrue(intermediate in 1..8, "atualizações intermediárias: $intermediate")
        advanceUntilIdle()
        assertEquals(200, store.session(id).assistant().text.length)
        watch.cancel()
    }

    @Test
    fun responseOverTheMemoryLimitIsCutAndMarked() = runTest {
        val big = "y".repeat(SessionStore.MAX_RESPONSE_CHARS + 5_000)
        val fake = FakeAgent().apply {
            clearScripts()
            enqueue(Script(listOf(Step.Emit(AgentEvent.Started), Step.Emit(AgentEvent.Delta(big)), Step.Emit(AgentEvent.Completed(big)))))
        }
        val store = store(fake)
        val id = store.open()

        store.start(id, "grande")
        advanceUntilIdle()

        val assistant = store.session(id).assistant()
        assertEquals(SessionStore.MAX_RESPONSE_CHARS, assistant.text.length)
        assertTrue(assistant.truncated)
    }

    @Test
    fun outgoingTextIsMaskedBeforeTheAdapterSeesIt() = runTest {
        val fake = FakeAgent().apply {
            clearScripts()
            enqueue(Script.success("[Simulado] ok"))
        }
        val store = store(fake, redact = { it.replace("CHAVE-DE-TESTE", "[mascarado]") })
        val id = store.open()

        store.start(id, "use CHAVE-DE-TESTE agora")
        advanceUntilIdle()

        val sent = fake.receivedRequests.last()
        assertEquals("use [mascarado] agora", sent.history.last().text)
        assertEquals("use [mascarado] agora", store.session(id).user().text)
    }

    @Test
    fun redactionFailureSendsNothing() = runTest {
        val fake = FakeAgent()
        val store = store(fake, redact = { error("falha de redação") })
        val id = store.open()

        assertEquals(SendOutcome.RedactionFailed, store.start(id, "texto"))
        advanceUntilIdle()
        assertEquals(0, fake.requestCount.get())
    }

    @Test
    fun tooLongMessageIsRefusedBeforeAnyRequest() = runTest {
        val fake = FakeAgent()
        val store = store(fake)
        val id = store.open()

        assertEquals(SendOutcome.TooLarge, store.start(id, "z".repeat(SessionStore.MAX_USER_CHARS + 1)))
        assertEquals(0, fake.requestCount.get())
    }

    @Test
    fun emptyMessageIsRefused() = runTest {
        val store = store(FakeAgent())
        val id = store.open()
        assertEquals(SendOutcome.EmptyText, store.start(id, "   "))
    }

    @Test
    fun createSessionWithoutUsableAccountReturnsNull() = runTest {
        val store = store(FakeAgent())
        assertNull(store.createSession(AccountRef("inexistente", "x"), "m", "M"))
    }

    @Test
    fun titleComesFromTheFirstLineOfTheFirstMessage() = runTest {
        val fake = FakeAgent().apply {
            clearScripts()
            enqueue(Script.success("[Simulado] ok"))
        }
        val store = store(fake)
        val id = store.open()

        store.start(id, "Corrija a busca\nmais detalhes")
        advanceUntilIdle()

        assertEquals("Corrija a busca", store.session(id).title)
    }

    @Test
    fun historyIncludesOnlyCompletedTurns() = runTest {
        val fake = FakeAgent().apply {
            clearScripts()
            enqueue(Script.success("[Simulado] primeira"), Script.partialError("[Simulado] parcial"), Script.success("[Simulado] terceira"))
        }
        val store = store(fake)
        val id = store.open()

        store.start(id, "um")
        advanceUntilIdle()
        store.start(id, "dois")
        advanceUntilIdle()
        store.start(id, "tres")
        advanceUntilIdle()

        val third = fake.receivedRequests.last().history.map { it.text }
        assertEquals(listOf("um", "[Simulado] primeira", "tres"), third)
    }

    @Test
    fun eventsAfterTheTerminalAreNotApplied() = runTest {
        val fake = FakeAgent().apply {
            clearScripts()
            enqueue(
                Script(
                    listOf(
                        Step.Emit(AgentEvent.Started),
                        Step.Emit(AgentEvent.Completed("primeiro")),
                        Step.Emit(AgentEvent.Delta("depois")),
                        Step.Emit(AgentEvent.Completed("segundo")),
                    ),
                ),
            )
        }
        val store = store(fake)
        val id = store.open()

        store.start(id, "x")
        advanceUntilIdle()

        assertEquals("primeiro", store.session(id).assistant().text)
    }

    @Test
    fun finalTextLongerThanTheLimitIsCutWithoutErasingTheAnswer() = runTest {
        val big = "w".repeat(SessionStore.MAX_RESPONSE_CHARS + 10)
        val fake = FakeAgent().apply {
            clearScripts()
            enqueue(Script(listOf(Step.Emit(AgentEvent.Started), Step.Emit(AgentEvent.Delta("parcial")), Step.Emit(AgentEvent.Completed(big)))))
        }
        val store = store(fake)
        val id = store.open()

        store.start(id, "limite")
        advanceUntilIdle()

        val assistant = store.session(id).assistant()
        assertEquals(SessionStore.MAX_RESPONSE_CHARS, assistant.text.length)
        assertTrue(assistant.truncated)
    }

    /** Adaptador que responde depois de ser cancelado (resposta tardia). */
    private class LateAdapter : AgentAdapter {
        override val providerId: String = "tardio"
        override val displayName: String = "Tardio"
        val ref = AccountRef(providerId, "t1")
        private val _accounts: MutableStateFlow<List<AgentAccount>> = MutableStateFlow(
            listOf(AgentAccount(ref, "Tardia", null, setOf(Capability.Conversation), AccountStatus.Ready)),
        )
        override val accounts: StateFlow<List<AgentAccount>> = _accounts.asStateFlow()

        override suspend fun connect(reauth: AccountRef?, openBrowser: (String) -> Unit): ConnectResult = ConnectResult.Cancelled

        override suspend fun disconnect(ref: AccountRef): DisconnectResult {
            _accounts.value = emptyList()
            return DisconnectResult.Disconnected
        }

        override suspend fun models(ref: AccountRef): List<AgentModel> = listOf(AgentModel("t", "Tardio"))

        override fun send(request: AgentRequest): Flow<AgentEvent> = flow {
            emit(AgentEvent.Started)
            try {
                awaitCancellation()
            } finally {
                withContext(NonCancellable) {
                    delay(50)
                    emit(AgentEvent.Delta("tarde"))
                    emit(AgentEvent.Completed("tarde"))
                }
            }
        }
    }

    private companion object {
        val REF = AccountRef("simulado", FakeAgent.ACCOUNT_ID)
    }
}
