package io.github.playertwo1.promptlens.agent.anthropic

import io.github.playertwo1.promptlens.agent.AndroidVaultKeys
import io.github.playertwo1.promptlens.agent.KeystoreBlobStore
import io.github.playertwo1.promptlens.agent.VaultKeys
import io.github.playertwo1.promptlens.agent.optStr
import io.github.playertwo1.promptlens.agent.reqLong
import io.github.playertwo1.promptlens.agent.str
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.put
import java.io.File
import java.security.SecureRandom
import java.util.Base64

/**
 * Cofre das chaves da API em [dir] (`noBackupFilesDir`), cifrado com Android Keystore AES-256-GCM
 * via [KeystoreBlobStore], como os dos outros provedores.
 */
class KeystoreAnthropicKeyVault internal constructor(
    dir: File,
    keys: VaultKeys,
    dispatcher: CoroutineDispatcher = Dispatchers.IO,
) : AnthropicKeyVault {
    constructor(dir: File) : this(dir, AndroidVaultKeys(KEY_ALIAS))

    private val store = KeystoreBlobStore(
        file = File(dir, VAULT_FILE),
        keys = keys,
        aad = AAD,
        label = LABEL,
        encode = ::encodeState,
        decode = ::decodeState,
        dispatcher = dispatcher,
    )

    override suspend fun accounts(): List<AnthropicAccount> = store.read()?.entries?.map { it.account }.orEmpty()

    override suspend fun key(accountId: String): String? = store.read()?.entries?.firstOrNull { it.account.id == accountId }?.key

    override suspend fun salt(): ByteArray {
        store.read()?.let { return it.salt }
        var salt = ByteArray(0)
        store.update { current -> (current ?: newState()).also { salt = it.salt } }
        return salt
    }

    override suspend fun save(account: AnthropicAccount, key: String) = store.update { current ->
        val state = current ?: newState()
        State(state.salt, state.entries.filterNot { it.account.id == account.id } + Entry(account, key))
    }

    override suspend fun delete(accountId: String) = store.updateIfPresent { state ->
        State(state.salt, state.entries.filterNot { it.account.id == accountId })
    }

    // Classes comuns (não data): o toString padrão não mostra a chave.
    private class Entry(val account: AnthropicAccount, val key: String)

    private class State(val salt: ByteArray, val entries: List<Entry>)

    private fun newState() = State(ByteArray(SALT_BYTES).also { SecureRandom().nextBytes(it) }, emptyList())

    private fun encodeState(state: State): String = buildJsonObject {
        put("v", 1)
        put("salt", Base64.getEncoder().encodeToString(state.salt))
        put(
            "accounts",
            buildJsonArray {
                state.entries.forEach { entry ->
                    add(
                        buildJsonObject {
                            put("id", entry.account.id)
                            put("suffix", entry.account.keySuffix)
                            put("organization", entry.account.organizationId)
                            put("key", entry.key)
                        },
                    )
                }
            },
        )
    }.toString()

    private fun decodeState(text: String): State {
        val root = Json.parseToJsonElement(text).jsonObject
        require(root.reqLong("v") == 1L) { "versão do cofre desconhecida" }
        return State(
            salt = Base64.getDecoder().decode(root.str("salt")),
            entries = root.getValue("accounts").jsonArray.map { item ->
                val obj = item.jsonObject
                Entry(AnthropicAccount(obj.str("id"), obj.str("suffix"), obj.optStr("organization")), obj.str("key"))
            },
        )
    }

    private companion object {
        const val KEY_ALIAS = "promptlens_anthropic_vault_v1"
        const val VAULT_FILE = "anthropic_vault.bin"
        const val AAD = "promptlens.anthropic.vault|v1"
        const val LABEL = "cofre da API Anthropic"
        const val SALT_BYTES = 32
    }
}
