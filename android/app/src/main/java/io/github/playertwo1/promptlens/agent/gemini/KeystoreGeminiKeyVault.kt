package io.github.playertwo1.promptlens.agent.gemini

import io.github.playertwo1.promptlens.agent.AndroidVaultKeys
import io.github.playertwo1.promptlens.agent.KeystoreSaltedKeyVault
import io.github.playertwo1.promptlens.agent.VaultKeys
import io.github.playertwo1.promptlens.agent.str
import java.io.File
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.serialization.json.put

/**
 * Cofre das chaves da API Gemini em [dir] (`noBackupFilesDir`), cifrado com Android Keystore
 * AES-256-GCM via [KeystoreSaltedKeyVault], como os dos outros provedores.
 */
class KeystoreGeminiKeyVault internal constructor(
    dir: File,
    keys: VaultKeys,
    dispatcher: CoroutineDispatcher = Dispatchers.IO,
) : GeminiKeyVault {
    constructor(dir: File) : this(dir, AndroidVaultKeys(KEY_ALIAS))

    private val vault = KeystoreSaltedKeyVault(
        file = File(dir, VAULT_FILE),
        keys = keys,
        aad = AAD,
        label = LABEL,
        accountId = GeminiAccount::id,
        encodeAccount = { account ->
            put("id", account.id)
            put("suffix", account.keySuffix)
        },
        decodeAccount = { obj ->
            GeminiAccount(obj.str("id"), obj.str("suffix"))
        },
        dispatcher = dispatcher,
    )

    override suspend fun accounts(): List<GeminiAccount> = vault.accounts()

    override suspend fun key(accountId: String): String? = vault.key(accountId)

    override suspend fun salt(): ByteArray = vault.salt()

    override suspend fun save(account: GeminiAccount, key: String) = vault.save(account, key)

    override suspend fun delete(accountId: String) = vault.delete(accountId)

    private companion object {
        const val KEY_ALIAS = "promptlens_gemini_vault_v1"
        const val VAULT_FILE = "gemini_vault.bin"
        const val AAD = "promptlens.gemini.vault|v1"
        const val LABEL = "cofre da API Gemini"
    }
}
