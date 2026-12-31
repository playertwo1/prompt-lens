package io.github.playertwo1.promptlens.agent

import io.github.playertwo1.promptlens.editor.FailureReason
import io.github.playertwo1.promptlens.editor.ImproveFailedException
import io.github.playertwo1.promptlens.editor.NoProviderException
import io.github.playertwo1.promptlens.editor.PreparedPayload
import io.github.playertwo1.promptlens.editor.ResultSource
import io.github.playertwo1.promptlens.editor.contextLevelOf
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.emitAll
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runTest
import org.junit.Test

class AgentImproverTest {
    private val ref = AccountRef("simulado", FakeAgent.ACCOUNT_ID)

    private fun payload(user: String = "pedido de teste"): PreparedPayload = PreparedPayload(
        draftId = "rascunho",
        revision = 1L,
        system = "sistema de teste",
        user = user,
        activeCommand = null,
        bypass = null,
        request = user,
        level = contextLevelOf(3),
        sources = emptyList(),
        omittedSources = emptyList(),
        maskedSecrets = 0,
        usedChars = 0,
        bytes = user.length,
    )

    @Test
    fun improvesThroughTheChosenAccountWithTheSystemAndUserPrompt() = runTest {
        val fake = FakeAgent().apply {
            clearScripts()
            enqueue(FakeAgent.Script.success("[Simulado] Melhorado.", delayMs = 0))
        }
        val improver = AgentImprover(listOf(fake), choice = { FunctionChoice(ref, "simulado-padrao") })

        val result = improver.improve(payload("melhore isto"))

        assertEquals("[Simulado] Melhorado.", result.text)
        val sent = fake.receivedRequests.single()
        assertEquals("sistema de teste", sent.system)
        assertEquals("melhore isto", sent.history.single().text)
        assertEquals("simulado-padrao", sent.model)
        assertEquals(ResultSource.Synthetic, improver.source)
    }

    @Test
    fun withoutSavedChoiceUsesTheFirstReadyAccount() = runTest {
        val fake = FakeAgent().apply {
            clearScripts()
            enqueue(FakeAgent.Script.success("[Simulado] Ok.", delayMs = 0))
        }
        val improver = AgentImprover(listOf(fake), choice = { FunctionChoice(null, null) })

        assertEquals("[Simulado] Ok.", improver.improve(payload()).text)
        assertEquals(ref, fake.receivedRequests.single().account)
    }

    @Test
    fun withoutAnyAdapterItBehavesAsNoProvider() = runTest {
        val improver = AgentImprover(emptyList(), choice = { FunctionChoice(null, null) })
        assertFailsWith<NoProviderException> { improver.improve(payload()) }
    }

    @Test
    fun pausedChosenAccountIsRefusedWithoutSendingAndNeverReplaced() = runTest {
        val fake = FakeAgent()
        val improver = AgentImprover(
            listOf(fake),
            choice = { FunctionChoice(ref, "simulado-padrao") },
            paused = { setOf(ref) },
        )

        val error = assertFailsWith<ImproveFailedException> { improver.improve(payload()) }

        assertEquals(FailureReason.ChosenUnavailable, error.reason)
        assertEquals(0, fake.requestCount.get())
    }

    @Test
    fun chosenAccountThatNeedsReauthIsRefusedWithReauthReason() = runTest {
        val fake = FakeAgent().apply { setStatus(AccountStatus.ReauthRequired) }
        val improver = AgentImprover(listOf(fake), choice = { FunctionChoice(ref, "simulado-padrao") })

        val error = assertFailsWith<ImproveFailedException> { improver.improve(payload()) }

        assertEquals(FailureReason.ReauthRequired, error.reason)
        assertEquals(0, fake.requestCount.get())
    }

    @Test
    fun savedModelThatDisappearedAsksForANewChoiceInsteadOfSubstituting() = runTest {
        val fake = FakeAgent()
        val improver = AgentImprover(listOf(fake), choice = { FunctionChoice(ref, "modelo-que-sumiu") })

        val error = assertFailsWith<ImproveFailedException> { improver.improve(payload()) }

        assertEquals(FailureReason.ModelRemoved, error.reason)
        assertEquals(0, fake.requestCount.get())
    }

    /** P1.9: falha de rede ao listar modelos é um motivo de erro, nunca "modelo removido" nem troca silenciosa. */
    @Test
    fun modelsNetworkErrorIsAFailureNotARemovedModel() = runTest {
        val fake = FakeAgent().apply { clearScripts() }
        val offline = object : AgentAdapter by fake {
            override suspend fun models(ref: AccountRef): List<AgentModel> = throw ModelsUnavailableException(AgentFailure.Offline)
        }
        val improver = AgentImprover(listOf(offline), choice = { FunctionChoice(ref, "simulado-padrao") })

        val error = assertFailsWith<ImproveFailedException> { improver.improve(payload()) }

        assertEquals(FailureReason.Offline, error.reason)
        assertTrue(fake.receivedRequests.isEmpty())
    }

    @Test
    fun providerFailuresMapToEditorReasons() = runTest {
        val fake = FakeAgent().apply {
            clearScripts()
            enqueue(FakeAgent.Script.usageLimit())
        }
        val improver = AgentImprover(listOf(fake), choice = { FunctionChoice(ref, null) })

        val error = assertFailsWith<ImproveFailedException> { improver.improve(payload()) }
        assertEquals(FailureReason.UsageLimit, error.reason)
    }

    @Test
    fun reauthFailureMapsToReauthReason() = runTest {
        val fake = FakeAgent().apply {
            clearScripts()
            enqueue(FakeAgent.Script.reauth())
        }
        val improver = AgentImprover(listOf(fake), choice = { FunctionChoice(ref, null) })

        val error = assertFailsWith<ImproveFailedException> { improver.improve(payload()) }
        assertEquals(FailureReason.ReauthRequired, error.reason)
    }

    @Test
    fun sourceNamesARealProviderByItsDisplayName() {
        val other = object : AgentAdapter by FakeAgent() {
            override val providerId: String = "codex-teste"
            override val displayName: String = "Codex de teste"
        }
        val improver = AgentImprover(listOf(other), choice = { FunctionChoice(AccountRef("codex-teste", "a"), null) })
        assertIs<ResultSource.Provider>(improver.source)
        assertEquals("Codex de teste", (improver.source as ResultSource.Provider).name)
    }

    /** Adaptador Codex de mentira: uma conta pronta, respostas fixas. Só o nome e o ID importam aqui. */
    private class CodexStandIn : AgentAdapter {
        override val providerId: String = "codex"
        override val displayName: String = "Codex"
        private val codexRef = AccountRef("codex", "conta-1")
        private val _accounts = MutableStateFlow(
            listOf(AgentAccount(codexRef, "Conta", null, setOf(Capability.Conversation), AccountStatus.Ready)),
        )
        override val accounts: StateFlow<List<AgentAccount>> = _accounts.asStateFlow()
        override suspend fun connect(reauth: AccountRef?, openBrowser: (String) -> Unit): ConnectResult = ConnectResult.Cancelled
        override suspend fun disconnect(ref: AccountRef): DisconnectResult = DisconnectResult.NotConnected
        override suspend fun models(ref: AccountRef): List<AgentModel> = listOf(AgentModel("gpt-teste", "GPT de teste"))
        override fun send(request: AgentRequest): Flow<AgentEvent> = flow {
            emit(AgentEvent.Started)
            emit(AgentEvent.Completed("[Codex] Melhorado."))
        }
    }

    @Test
    fun simulatedWithoutSavedChoiceIsLabelledSynthetic() = runTest {
        val fake = FakeAgent().apply {
            clearScripts()
            enqueue(FakeAgent.Script.success("[Simulado] Ok.", delayMs = 0))
        }
        val improver = AgentImprover(listOf(fake), choice = { FunctionChoice(null, null) })

        assertEquals(ResultSource.Synthetic, improver.source)
        assertEquals(ResultSource.Synthetic, improver.improve(payload()).source)
    }

    @Test
    fun codexWithoutSavedChoiceIsNamedCodexNotNone() = runTest {
        val codex = CodexStandIn()
        val improver = AgentImprover(listOf(codex), choice = { FunctionChoice(null, null) })

        assertEquals(ResultSource.Provider(name = "Codex"), improver.source)
        val result = improver.improve(payload())
        assertEquals("[Codex] Melhorado.", result.text)
        assertEquals(ResultSource.Provider(name = "Codex"), result.source)
    }

    @Test
    fun changingTheChoiceDuringASendDoesNotChangeTheOrigin() = runTest {
        val codexRef = AccountRef("codex", "conta-1")
        var choice = FunctionChoice(ref, null)
        val fake = FakeAgent().apply {
            clearScripts()
            enqueue(FakeAgent.Script.success("[Simulado] Ok.", delayMs = 0))
        }
        // Enquanto o envio roda, a escolha salva muda para o Codex. O resultado deve continuar Simulado.
        val switching = object : AgentAdapter by fake {
            override fun send(request: AgentRequest): Flow<AgentEvent> = flow {
                choice = FunctionChoice(codexRef, null)
                emitAll(fake.send(request))
            }
        }
        val improver = AgentImprover(listOf(switching), choice = { choice })

        val result = improver.improve(payload())

        assertEquals(codexRef, choice.account)
        assertEquals(ResultSource.Synthetic, result.source)
    }

    /** Adaptador controlável para verificar reatividade de [AgentImprover.sourceFlow]. */
    private class MutableAdapter(
        override val providerId: String,
        override val displayName: String,
        initial: List<AgentAccount> = emptyList(),
    ) : AgentAdapter {
        private val _accounts = MutableStateFlow(initial)
        override val accounts: StateFlow<List<AgentAccount>> = _accounts.asStateFlow()
        fun setAccounts(next: List<AgentAccount>) {
            _accounts.value = next
        }
        override suspend fun connect(reauth: AccountRef?, openBrowser: (String) -> Unit): ConnectResult = ConnectResult.Cancelled
        override suspend fun disconnect(ref: AccountRef): DisconnectResult = DisconnectResult.NotConnected
        override suspend fun models(ref: AccountRef): List<AgentModel> = emptyList()
        override fun send(request: AgentRequest): Flow<AgentEvent> = flow {}
    }

    @Test
    fun sourceFlowEmitsUpdatesWhenAccountsChoiceOrPausedChange() = runTest {
        val codexRef = AccountRef("codex", "c1")
        val claudeRef = AccountRef("claude", "a1")
        val codexAccount = AgentAccount(codexRef, "Codex 1", null, setOf(Capability.Conversation), AccountStatus.Ready)
        val claudeAccount = AgentAccount(claudeRef, "Claude 1", null, setOf(Capability.Conversation), AccountStatus.Ready)

        val codex = MutableAdapter("codex", "Codex")
        val claude = MutableAdapter("claude", "Claude")
        val choiceFlow = MutableStateFlow(FunctionChoice(null, null))
        val pausedFlow = MutableStateFlow<Set<AccountRef>>(emptySet())

        val improver = AgentImprover(
            adapters = listOf(codex, claude),
            choice = { choiceFlow.value },
            paused = { pausedFlow.value },
            choiceFlow = choiceFlow,
            pausedFlow = pausedFlow,
        )

        val emissions = mutableListOf<ResultSource>()
        val collectJob = backgroundScope.launch(UnconfinedTestDispatcher(testScheduler)) {
            improver.sourceFlow.collect { emissions += it }
        }

        // Inicialmente sem contas.
        assertEquals(listOf(ResultSource.Provider("")), emissions)

        // Conectar Codex atualiza para Provider("Codex").
        codex.setAccounts(listOf(codexAccount))
        assertEquals(ResultSource.Provider("Codex"), emissions.last())

        // Conectar Claude e escolher Claude atualiza para Provider("Claude").
        claude.setAccounts(listOf(claudeAccount))
        choiceFlow.value = FunctionChoice(claudeRef, null)
        assertEquals(ResultSource.Provider("Claude"), emissions.last())

        // Limpar escolha explícita volta para o primeiro pronto (Codex).
        choiceFlow.value = FunctionChoice(null, null)
        assertEquals(ResultSource.Provider("Codex"), emissions.last())

        // Pausar Codex faz cair para a próxima pronta (Claude).
        pausedFlow.value = setOf(codexRef)
        assertEquals(ResultSource.Provider("Claude"), emissions.last())

        // Pausar ambas deixa sem conta disponível.
        pausedFlow.value = setOf(codexRef, claudeRef)
        assertEquals(ResultSource.Provider(""), emissions.last())

        // Despausar Codex restaura Provider("Codex").
        pausedFlow.value = setOf(claudeRef)
        assertEquals(ResultSource.Provider("Codex"), emissions.last())

        // Desconectar Codex deixa sem conta (Claude ainda pausada).
        codex.setAccounts(emptyList())
        assertEquals(ResultSource.Provider(""), emissions.last())

        collectJob.cancel()
    }

    @Test
    fun sourceFlowEmitsEmptyProviderWhenNoAdaptersExist() = runTest {
        val improver = AgentImprover(emptyList(), choice = { FunctionChoice(null, null) })
        assertEquals(ResultSource.Provider(""), improver.sourceFlow.first())
    }

    @Test
    fun publishesTheTextWhileItArrivesAtMostOnceInAShortInterval() = runTest {
        val steps = listOf("a", "b", "c").map { FakeAgent.Step.Emit(AgentEvent.Delta(it)) } + FakeAgent.Step.Emit(AgentEvent.Completed("abc"))
        val fake = FakeAgent().apply {
            clearScripts()
            enqueue(FakeAgent.Script(steps))
        }
        val clock = ArrayDeque(listOf(0L, 50L, 1_000L))
        val improver = AgentImprover(listOf(fake), choice = { FunctionChoice(ref, null) }, nowMs = { clock.removeFirst() })
        val seen = mutableListOf<String>()

        val result = improver.improve(payload()) { seen += it }

        assertEquals(listOf("a", "abc"), seen)
        assertEquals("abc", result.text)
    }
}
