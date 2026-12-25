package io.github.playertwo1.promptlens.agent

import android.content.Context
import android.content.ContextWrapper
import android.content.SharedPreferences
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class A4bCentralTest {

    private val accA1 = AccountRef("provA", "u1", organizationId = "org1")
    private val accA2 = AccountRef("provA", "u2", organizationId = "org1")
    private val accB1 = AccountRef("provB", "u3")

    @Test
    fun `forgetAccount safely cleans up previously stored legacy swarm keys`() {
        val ctx = inMemoryContext()
        val rawPrefs = ctx.getSharedPreferences("promptlens_agentes", Context.MODE_PRIVATE)
        rawPrefs.edit()
            .putString("swarm.account", "provA|u1|org1")
            .putString("swarm.model", "legacy-model")
            .putString("swarm.effort", "high")
            .apply()

        val prefs = AgentPreferences(ctx)
        prefs.forgetAccount(accA2)
        assertTrue(rawPrefs.contains("swarm.account"))

        prefs.forgetAccount(accA1)
        assertFalse(rawPrefs.contains("swarm.account"))
        assertFalse(rawPrefs.contains("swarm.model"))
        assertFalse(rawPrefs.contains("swarm.effort"))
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
