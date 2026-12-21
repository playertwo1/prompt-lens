package io.github.playertwo1.promptlens.agent.claude

import io.github.playertwo1.promptlens.agent.AndroidVaultKeys
import io.github.playertwo1.promptlens.agent.KeystoreBlobStore
import io.github.playertwo1.promptlens.agent.VaultKeys
import io.github.playertwo1.promptlens.agent.decodeVaultAccounts
import io.github.playertwo1.promptlens.agent.encodeVaultAccounts
import io.github.playertwo1.promptlens.agent.optObj
import io.github.playertwo1.promptlens.agent.optStr
import io.github.playertwo1.promptlens.agent.reqLong
import io.github.playertwo1.promptlens.agent.str
import java.io.File
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

/**
 * Cofre de contas do Claude em [dir] (`noBackupFilesDir`), cifrado com Android Keystore AES-256-GCM
 * via [KeystoreBlobStore].
 */
class KeystoreClaudeVault internal constructor(
    dir: File,
    keys: VaultKeys,
    dispatcher: CoroutineDispatcher = Dispatchers.IO,
) : ClaudeVault {
    constructor(dir: File) : this(dir, AndroidVaultKeys(KEY_ALIAS))

    private val store = KeystoreBlobStore(
        file = File(dir, VAULT_FILE),
        keys = keys,
        aad = AAD,
        label = LABEL,
        encode = { entries -> encodeVaultAccounts(entries, ::encodeEntry) },
        decode = { text -> decodeVaultAccounts(text, ::decodeEntry) },
        dispatcher = dispatcher,
    )

    override suspend fun accounts(): List<ClaudeAccount> =
        store.read()?.map { it.account }.orEmpty()

    override suspend fun accountSnapshots(): List<ClaudeAccountSnapshot> =
        store.read()?.map {
            ClaudeAccountSnapshot(account = it.account, hasTokens = it.tokens != null)
        }.orEmpty()

    override suspend fun load(accountId: String): ClaudeTokens? =
        store.read()?.firstOrNull { it.account.id == accountId }?.tokens

    override suspend fun loadEntry(accountId: String): ClaudeAccountEntry? =
        store.read()?.firstOrNull { it.account.id == accountId }?.let {
            ClaudeAccountEntry(account = it.account, tokens = it.tokens)
        }

    override suspend fun loadAll(): List<Pair<ClaudeAccount, ClaudeTokens?>> =
        store.read()?.map { it.account to it.tokens }.orEmpty()

    override suspend fun save(account: ClaudeAccount, tokens: ClaudeTokens) =
        store.update { it.orEmpty().filterNot { e -> e.account.id == account.id } + Entry(account, tokens) }

    override suspend fun delete(accountId: String) =
        store.updateIfPresent { entries -> entries.filterNot { it.account.id == accountId } }

    internal data class Entry(val account: ClaudeAccount, val tokens: ClaudeTokens?)

    private companion object {
        const val KEY_ALIAS = "promptlens_claude_vault_v1"
        const val VAULT_FILE = "claude_vault.bin"
        const val AAD = "promptlens.claude.vault|v1"
        const val LABEL = "cofre do Claude"

        fun encodeEntry(entry: Entry): JsonObject = buildJsonObject {
            put("id", entry.account.id)
            put("email", entry.account.email)
            put("displayName", entry.account.displayName)
            entry.tokens?.let { t ->
                put("tokens", buildJsonObject {
                    put("accessToken", t.accessToken)
                    put("refreshToken", t.refreshToken)
                    put("expiresAtMs", t.expiresAtMs)
                })
            }
        }

        fun decodeEntry(obj: JsonObject): Entry = Entry(
            account = ClaudeAccount(
                id = obj.str("id"),
                email = obj.optStr("email"),
                displayName = obj.optStr("displayName"),
            ),
            tokens = obj.optObj("tokens")?.let { t ->
                ClaudeTokens(
                    accessToken = t.str("accessToken"),
                    refreshToken = t.str("refreshToken"),
                    expiresAtMs = t.reqLong("expiresAtMs"),
                )
            },
        )
    }
}
