package io.github.playertwo1.promptlens.agent.autonomy

import android.content.Context
import io.github.playertwo1.promptlens.agent.AccountRef

/** Armazenamento mínimo de texto por chave. SharedPreferences em produção; mapa em memória nos testes. */
interface KeyValueStore {
    fun get(key: String): String?
    fun put(key: String, value: String)
    fun remove(key: String)
    fun keys(): Set<String>
}

class SharedPreferencesStore(context: Context, file: String = FILE) : KeyValueStore {
    private val prefs = context.applicationContext.getSharedPreferences(file, Context.MODE_PRIVATE)

    override fun get(key: String): String? = try {
        prefs.getString(key, null)
    } catch (wrongType: ClassCastException) {
        null // valor corrompido com outro tipo: tratado como ausente (Supervisionado)
    }

    override fun put(key: String, value: String) = prefs.edit().putString(key, value).apply()

    override fun remove(key: String) = prefs.edit().remove(key).apply()

    override fun keys(): Set<String> = prefs.all.keys.toSet()

    private companion object {
        const val FILE = "promptlens_autonomia"
    }
}

/**
 * Modo padrão por conta e identificador estável de projeto. Só vale para sessões novas: uma sessão aberta
 * guarda o próprio modo. Sem preferência, ou com valor corrompido, o padrão é Supervisionado. Duas contas
 * nunca compartilham padrão. Só guarda o nome do modo, nenhum conteúdo.
 */
class AutonomyDefaults(private val store: KeyValueStore) {
    fun defaultFor(account: AccountRef, projectId: String?): AutonomyMode {
        if (projectId.isNullOrBlank()) return AutonomyMode.Supervised
        return AutonomyMode.fromStored(store.get(key(account, projectId)))
    }

    fun setDefault(account: AccountRef, projectId: String, mode: AutonomyMode) {
        require(projectId.isNotBlank()) { "O padrão exige um projeto" }
        store.put(key(account, projectId), mode.storageKey)
    }

    /** Ao desconectar a conta, os padrões dela somem; os das outras contas ficam. */
    fun forgetAccount(account: AccountRef) {
        val prefix = accountPrefix(account)
        store.keys().filter { it.startsWith(prefix) }.forEach(store::remove)
    }

    private fun accountPrefix(account: AccountRef) = "default$SEP${account.providerId}$SEP${account.accountId}$SEP"

    private fun key(account: AccountRef, projectId: String) = accountPrefix(account) + projectId

    private companion object {
        const val SEP = "\u001F"
    }
}
