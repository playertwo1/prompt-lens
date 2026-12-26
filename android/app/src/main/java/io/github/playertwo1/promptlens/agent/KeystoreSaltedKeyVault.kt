package io.github.playertwo1.promptlens.agent

import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonObjectBuilder
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.put
import java.io.File
import java.security.SecureRandom
import java.util.Base64

/**
 * Cofre genérico para chaves de API cifrado via [KeystoreBlobStore], com sal aleatório de 32 bytes
 * persistido junto das contas no formato JSON versão 1.
 */
internal class KeystoreSaltedKeyVault<A>(
    file: File,
    keys: VaultKeys,
    aad: String,
    label: String,
    private val accountId: (A) -> String,
    private val encodeAccount: JsonObjectBuilder.(A) -> Unit,
    private val decodeAccount: (JsonObject) -> A,
    dispatcher: CoroutineDispatcher = Dispatchers.IO,
) {
    private val store = KeystoreBlobStore(
        file = file,
        keys = keys,
        aad = aad,
        label = label,
        encode = ::encodeState,
        decode = ::decodeState,
        dispatcher = dispatcher,
    )

    suspend fun accounts(): List<A> = store.read()?.entries?.map { it.account }.orEmpty()

    suspend fun key(accountId: String): String? = store.read()?.entries?.firstOrNull { this.accountId(it.account) == accountId }?.key

    suspend fun salt(): ByteArray {
        store.read()?.let { return it.salt }
        var salt = ByteArray(0)
        store.update { current -> (current ?: newState()).also { salt = it.salt } }
        return salt
    }

    suspend fun save(account: A, key: String) = store.update { current ->
        val state = current ?: newState()
        val id = accountId(account)
        State(state.salt, state.entries.filterNot { accountId(it.account) == id } + Entry(account, key))
    }

    suspend fun delete(accountId: String) = store.updateIfPresent { state ->
        State(state.salt, state.entries.filterNot { this.accountId(it.account) == accountId })
    }

    // Classes comuns (não data): o toString padrão não mostra a chave.
    private class Entry<A>(val account: A, val key: String)

    private class State<A>(val salt: ByteArray, val entries: List<Entry<A>>)

    private fun newState() = State<A>(ByteArray(SALT_BYTES).also { SecureRandom().nextBytes(it) }, emptyList())

    private fun encodeState(state: State<A>): String = buildJsonObject {
        put("v", 1)
        put("salt", Base64.getEncoder().encodeToString(state.salt))
        put(
            "accounts",
            buildJsonArray {
                state.entries.forEach { entry ->
                    add(
                        buildJsonObject {
                            encodeAccount(entry.account)
                            put("key", entry.key)
                        },
                    )
                }
            },
        )
    }.toString()

    private fun decodeState(text: String): State<A> {
        val root = Json.parseToJsonElement(text).jsonObject
        require(root.reqLong("v") == 1L) { "versão do cofre desconhecida" }
        return State(
            salt = Base64.getDecoder().decode(root.str("salt")),
            entries = root.getValue("accounts").jsonArray.map { item ->
                val obj = item.jsonObject
                Entry(decodeAccount(obj), obj.str("key"))
            },
        )
    }

    private companion object {
        const val SALT_BYTES = 32
    }
}
