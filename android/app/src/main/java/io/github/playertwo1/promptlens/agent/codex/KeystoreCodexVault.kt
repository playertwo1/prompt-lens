package io.github.playertwo1.promptlens.agent.codex

import io.github.playertwo1.promptlens.agent.AndroidVaultKeys
import io.github.playertwo1.promptlens.agent.KeystoreBlobStore
import io.github.playertwo1.promptlens.agent.VaultKeys
import io.github.playertwo1.promptlens.agent.decodeVaultAccounts
import io.github.playertwo1.promptlens.agent.encodeVaultAccounts
import io.github.playertwo1.promptlens.agent.optObj
import io.github.playertwo1.promptlens.agent.optStr
import io.github.playertwo1.promptlens.agent.reqLong
import io.github.playertwo1.promptlens.agent.str
import io.github.playertwo1.promptlens.agent.writeFileAtomically
import io.github.playertwo1.promptlens.codex.CodexAccount
import io.github.playertwo1.promptlens.codex.CodexAccountEntry
import io.github.playertwo1.promptlens.codex.CodexAccountSnapshot
import io.github.playertwo1.promptlens.codex.CodexTokens
import io.github.playertwo1.promptlens.codex.CodexVault
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import java.io.File
import java.util.UUID

/**
 * Cofre de contas do Codex. Delega a cifragem AES-256-GCM e a escrita atômica ao [KeystoreBlobStore];
 * o identificador do host fica num arquivo separado, sem segredo.
 */
class KeystoreCodexVault internal constructor(
    dir: File,
    keys: VaultKeys,
    private val dispatcher: CoroutineDispatcher = Dispatchers.IO,
) : CodexVault {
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
    private val hostMutex = Mutex()
    private val hostFile = File(dir, HOST_FILE)

    override suspend fun load(accountId: String): CodexTokens? = store.read()?.firstOrNull { it.account.id == accountId }?.tokens

    override suspend fun loadEntry(accountId: String): CodexAccountEntry? = store.read()?.firstOrNull { it.account.id == accountId }?.let {
        CodexAccountEntry(account = it.account, tokens = it.tokens)
    }

    override suspend fun save(account: CodexAccount, tokens: CodexTokens) = store.update { it.orEmpty().filterNot { e -> e.account.id == account.id } + Entry(account, tokens) }

    override suspend fun clearTokens(accountId: String) = store.updateIfPresent { entries -> entries.map { if (it.account.id == accountId) it.copy(tokens = null) else it } }

    override suspend fun remove(accountId: String) = store.updateIfPresent { entries -> entries.filterNot { it.account.id == accountId } }

    override suspend fun accounts(): List<CodexAccount> = store.read()?.map { it.account }.orEmpty()

    override suspend fun accountSnapshots(): List<CodexAccountSnapshot> = store.read()?.map {
        CodexAccountSnapshot(account = it.account, hasTokens = it.tokens != null)
    }.orEmpty()

    override suspend fun hostId(): String = hostMutex.withLock {
        withContext(dispatcher) {
            val existing = runCatching { hostFile.readText().trim() }.getOrNull()
            if (existing != null && HOST_ID_REGEX.matches(existing)) return@withContext existing
            val created = "urn:uuid:${UUID.randomUUID()}"
            writeFileAtomically(hostFile, created.toByteArray(Charsets.UTF_8))
            created
        }
    }

    internal data class Entry(val account: CodexAccount, val tokens: CodexTokens?)

    private companion object {
        const val KEY_ALIAS = "promptlens.codex.vault.v1"
        const val VAULT_FILE = "codex-vault.bin"
        const val HOST_FILE = "codex-host.id"
        const val AAD = "promptlens.codex.vault|v1"
        const val LABEL = "cofre do Codex"
        val HOST_ID_REGEX = Regex("urn:uuid:[0-9a-fA-F-]{36}")

        fun encodeEntry(entry: Entry): JsonObject = buildJsonObject {
            put("id", entry.account.id)
            put("clientId", entry.account.clientId)
            put("displayName", entry.account.displayName)
            put("email", entry.account.email)
            entry.tokens?.let { t ->
                put(
                    "tokens",
                    buildJsonObject {
                        put("access", t.access)
                        put("refresh", t.refresh)
                        put("idToken", t.idToken)
                        put("expiresAt", t.expiresAtEpochMs)
                    },
                )
            }
        }

        fun decodeEntry(obj: JsonObject): Entry = Entry(
            account = CodexAccount(
                id = obj.str("id"),
                clientId = obj.str("clientId"),
                displayName = obj.optStr("displayName"),
                email = obj.optStr("email"),
            ),
            tokens = obj.optObj("tokens")?.let { t ->
                CodexTokens(
                    access = t.str("access"),
                    refresh = t.str("refresh"),
                    idToken = t.optStr("idToken"),
                    expiresAtEpochMs = t.reqLong("expiresAt"),
                )
            },
        )
    }
}
