package io.github.playertwo1.promptlens.agent

import android.content.Context
import android.content.ContextWrapper
import android.content.SharedPreferences
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.emptyFlow
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class A4bCentralTest {

    private val accA1 = AccountRef("provA", "u1", organizationId = "org1")
    private val accA2 = AccountRef("provA", "u2", organizationId = "org1")
    private val accB1 = AccountRef("provB", "u3")

    private fun fakeAdapter(
        providerId: String,
        initialAccounts: List<AgentAccount>,
        quotaHandler: suspend (AccountRef) -> QuotaFetchResult = { QuotaFetchResult.Unavailable },
        efforts: List<String> = emptyList(),
    ): AgentAdapter = object : AgentAdapter {
        override val providerId: String = providerId
        override val displayName: String = providerId
        override val accounts: StateFlow<List<AgentAccount>> = MutableStateFlow(initialAccounts)
        override suspend fun connect(reauth: AccountRef?, openBrowser: (String) -> Unit) =
            ConnectResult.Cancelled
        override suspend fun disconnect(ref: AccountRef) = DisconnectResult.Disconnected
        override suspend fun models(ref: AccountRef) = listOf(AgentModel("m1", "Model 1"))
        override fun send(request: AgentRequest): Flow<AgentEvent> = emptyFlow()
        override suspend fun fetchQuota(ref: AccountRef): QuotaFetchResult = quotaHandler(ref)
        override fun supportedEfforts(ref: AccountRef, modelId: String, function: AgentFunction) = efforts
    }

    @Test
    fun `two accounts same provider and one other provider share org quota without duplicating`() = runBlocking {
        val store = QuotaStore(clockMs = { 10_000L })
        val sharedWindow = QuotaWindow(
            id = "org-weekly",
            label = "Semanal",
            unit = QuotaUnit.Percent,
            limit = 100.0,
            remaining = 60.0,
            resetsAtEpochMs = 20_000L,
            sharedScope = "org1",
        )
        store.putSnapshot(AccountQuotaSnapshot(accA1, listOf(sharedWindow), QuotaReadingSource.Official, 10_000L))
        store.putSnapshot(AccountQuotaSnapshot(accA2, listOf(sharedWindow.copy(remaining = 60.0)), QuotaReadingSource.Official, 10_000L))
        store.putSnapshot(AccountQuotaSnapshot(accB1, listOf(QuotaWindow("w", "Semanal", QuotaUnit.Percent, 100.0, 80.0)), QuotaReadingSource.Official, 10_000L))

        // Atualiza accA1 para 45% -> deve propagar para accA2 (mesma org/sharedScope), sem afetar accB1
        store.putSnapshot(AccountQuotaSnapshot(accA1, listOf(sharedWindow.copy(remaining = 45.0)), QuotaReadingSource.Official, 11_000L))

        assertEquals(45.0, store.snapshotFor(accA1)?.windows?.first()?.remaining)
        assertEquals(45.0, store.snapshotFor(accA2)?.windows?.first()?.remaining)
        assertEquals(80.0, store.snapshotFor(accB1)?.windows?.first()?.remaining)
    }

    @Test
    fun `refresh failure preserves last known value with stale flag and coalesces concurrent reads`() = runBlocking {
        var calls = 0
        var shouldFail = false
        val adapter = fakeAdapter(
            providerId = "provA",
            initialAccounts = listOf(AgentAccount(accA1, "A1", null, setOf(Capability.Improve), AccountStatus.Ready)),
            quotaHandler = {
                calls++
                delay(20)
                if (shouldFail) {
                    QuotaFetchResult.Failed("503")
                } else {
                    QuotaFetchResult.Available(
                        AccountQuotaSnapshot(
                            ref = accA1,
                            windows = listOf(QuotaWindow("w", "5h", QuotaUnit.Percent, 100.0, 50.0)),
                            source = QuotaReadingSource.Official,
                            fetchedAtEpochMs = 1_000L,
                        ),
                    )
                }
            },
        )
        val store = QuotaStore(clockMs = { 2_000L })

        // Leituras simultâneas são agrupadas em 1 única chamada ao adaptador
        val results = listOf(
            async { store.refresh(accA1, adapter) },
            async { store.refresh(accA1, adapter) },
        ).awaitAll()
        assertEquals(1, calls)
        assertEquals(50.0, results.first()?.windows?.first()?.remaining)
        assertFalse(results.first()!!.isStale)

        // Falha na atualização conserva último valor e marca isStale = true
        shouldFail = true
        val failed = store.refresh(accA1, adapter)
        assertNotNull(failed)
        assertTrue(failed!!.isStale)
        assertEquals(50.0, failed.windows.first().remaining)
        assertEquals("503", failed.error)
    }

    @Test
    fun `unknown quota, zero balance, expired token and missing effort are represented cleanly`() = runBlocking {
        val adapter = fakeAdapter(
            providerId = "provA",
            initialAccounts = listOf(
                AgentAccount(accA1, "A1", null, setOf(Capability.Improve), AccountStatus.ReauthRequired),
            ),
            efforts = emptyList(),
        )
        val testRes = adapter.testConnection(accA1)
        assertTrue(testRes is AccountTestResult.Failed)
        assertTrue(adapter.supportedEfforts(accA1, "m1", AgentFunction.Improve).isEmpty())

        val store = QuotaStore()
        assertNull(store.refresh(accA1, adapter)) // cota desconhecida -> null (Indisponível)

        store.putSnapshot(
            AccountQuotaSnapshot(
                ref = accA1,
                windows = listOf(QuotaWindow("w", "5h", QuotaUnit.Percent, 100.0, 0.0)),
                source = QuotaReadingSource.Official,
                fetchedAtEpochMs = 1_000L,
            ),
        )
        assertEquals(0.0, store.snapshotFor(accA1)?.windows?.first()?.remaining)
    }

    @Test
    fun `precedence session over project over global and disconnect does not affect other accounts`() {
        val ctx = inMemoryContext()
        val prefs = AgentPreferences(ctx)
        prefs.setImprove(FunctionChoice(accA1, "m-global"))
        prefs.setConversation(FunctionChoice(accB1, "m-agent-global"))
        prefs.setProjectChoice("proj1", AgentFunction.Improve, FunctionChoice(accA2, "m-proj"))
        prefs.setSessionChoice("sess1", AgentFunction.Improve, FunctionChoice(accB1, "m-sess"))

        // Precedência: sessão > projeto > global (separando Melhorar e Agente)
        val effSess = prefs.resolveEffectiveChoice(AgentFunction.Improve, "proj1", "sess1")
        assertEquals(ChoiceSource.Session, effSess.source)
        assertEquals(accB1, effSess.choice.account)

        val effProj = prefs.resolveEffectiveChoice(AgentFunction.Improve, "proj1", "other-sess")
        assertEquals(ChoiceSource.Project, effProj.source)
        assertEquals(accA2, effProj.choice.account)

        val effGlobalAgent = prefs.resolveEffectiveChoice(AgentFunction.Agent, "proj1", "sess1")
        assertEquals(ChoiceSource.Global, effGlobalAgent.source)
        assertEquals(accB1, effGlobalAgent.choice.account)

        // Desconectar accA2 limpa proj1 e sinaliza projeto afetado, sem tocar em accA1 ou accB1
        prefs.forgetAccount(accA2)
        assertTrue("proj1" in prefs.affectedProjects.value)
        assertEquals(accA1, prefs.improve.value.account)
        assertEquals(accB1, prefs.conversation.value.account)
    }

    private fun inMemoryContext(): Context {
        val map = mutableMapOf<String, Any?>()
        val sp = object : SharedPreferences {
            override fun getAll(): MutableMap<String, *> = map
            override fun getString(key: String?, defValue: String?) = map[key] as? String ?: defValue
            @Suppress("UNCHECKED_CAST")
            override fun getStringSet(key: String?, defValues: MutableSet<String>?) =
                (map[key] as? MutableSet<String>) ?: defValues
            override fun getInt(key: String?, defValue: Int) = map[key] as? Int ?: defValue
            override fun getLong(key: String?, defValue: Long) = map[key] as? Long ?: defValue
            override fun getFloat(key: String?, defValue: Float) = map[key] as? Float ?: defValue
            override fun getBoolean(key: String?, defValue: Boolean) = map[key] as? Boolean ?: defValue
            override fun contains(key: String?) = map.containsKey(key)
            override fun edit(): SharedPreferences.Editor = object : SharedPreferences.Editor {
                override fun putString(key: String?, value: String?) = apply { if (key != null) map[key] = value }
                override fun putStringSet(key: String?, values: MutableSet<String>?) = apply { if (key != null) map[key] = values }
                override fun putInt(key: String?, value: Int) = apply { if (key != null) map[key] = value }
                override fun putLong(key: String?, value: Long) = apply { if (key != null) map[key] = value }
                override fun putFloat(key: String?, value: Float) = apply { if (key != null) map[key] = value }
                override fun putBoolean(key: String?, value: Boolean) = apply { if (key != null) map[key] = value }
                override fun remove(key: String?) = apply { map.remove(key) }
                override fun clear() = apply { map.clear() }
                override fun commit(): Boolean = true
                override fun apply() {}
            }
            override fun registerOnSharedPreferenceChangeListener(l: SharedPreferences.OnSharedPreferenceChangeListener?) {}
            override fun unregisterOnSharedPreferenceChangeListener(l: SharedPreferences.OnSharedPreferenceChangeListener?) {}
        }
        return object : ContextWrapper(null) {
            override fun getApplicationContext(): Context = this
            override fun getSharedPreferences(name: String?, mode: Int): SharedPreferences = sp
        }
    }
}
