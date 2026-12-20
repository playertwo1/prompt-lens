package io.github.playertwo1.promptlens.agent

import io.github.playertwo1.promptlens.editor.PreparedPayload
import io.github.playertwo1.promptlens.editor.contextLevelOf
import kotlinx.coroutines.async
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Test

class AccountRestorationTest {
    private val codexRef = AccountRef("codex", "conta-1")
    private val codexAccount = AgentAccount(codexRef, "Conta", null, setOf(Capability.Conversation), AccountStatus.Ready)

    /** Adaptador que restaura uma conta (ou falha ao restaurar, se [failure] não for nulo). */
    private class RestoringAdapter(
        override val providerId: String,
        private val failure: Throwable? = null,
        private val restored: AgentAccount? = null,
    ) : AgentAdapter {
        override val displayName: String = providerId
        private val _accounts = MutableStateFlow<List<AgentAccount>>(emptyList())
        override val accounts: StateFlow<List<AgentAccount>> = _accounts.asStateFlow()

        override suspend fun restoreAccounts() {
            failure?.let { throw it }
            restored?.let { _accounts.value = listOf(it) }
        }

        override suspend fun connect(reauth: AccountRef?, openBrowser: (String) -> Unit): ConnectResult = ConnectResult.Cancelled
        override suspend fun disconnect(ref: AccountRef): DisconnectResult = DisconnectResult.NotConnected
        override suspend fun models(ref: AccountRef): List<AgentModel> = listOf(AgentModel("modelo-teste", "Modelo"))
        override fun send(request: AgentRequest): Flow<AgentEvent> = flow {
            emit(AgentEvent.Completed("[Codex] Melhorado."))
        }
    }

    private fun payload(): PreparedPayload = PreparedPayload(
        draftId = "rascunho",
        revision = 1L,
        system = "sistema de teste",
        user = "pedido de teste",
        activeCommand = null,
        bypass = null,
        request = "pedido de teste",
        level = contextLevelOf(3),
        sources = emptyList(),
        omittedSources = emptyList(),
        maskedSecrets = 0,
        usedChars = 0,
        bytes = 16,
    )

    @Test
    fun aFailingProviderDoesNotBlockTheOthersNorThrow() = runTest {
        val broken = RestoringAdapter("codex", failure = IllegalStateException("cofre ilegível"))
        val healthy = RestoringAdapter("outro", restored = AgentAccount(AccountRef("outro", "a"), "Conta", null, setOf(Capability.Conversation), AccountStatus.Ready))
        val restoration = AccountRestoration(listOf(broken, healthy))

        restoration.run()

        assertTrue(restoration.done.value)
        assertEquals(1, healthy.accounts.value.size)
        assertTrue(broken.accounts.value.isEmpty())
    }

    @Test
    fun improveWaitsForTheRestorationInsteadOfRefusingTheSavedAccount() = runTest {
        val codex = RestoringAdapter("codex", restored = codexAccount)
        val restoration = AccountRestoration(listOf(codex))
        val improver = AgentImprover(
            listOf(codex),
            choice = { FunctionChoice(null, null) },
            awaitRestored = { restoration.awaitRestored(timeoutMillis = 10_000) },
        )

        val pending = async { improver.improve(payload()) }
        runCurrent()
        assertTrue(!pending.isCompleted, "Melhorar não deveria decidir a conta antes da restauração")

        restoration.run()

        assertEquals("[Codex] Melhorado.", pending.await().text)
    }
}
