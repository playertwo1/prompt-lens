package io.github.playertwo1.promptlens.agent

import io.github.playertwo1.promptlens.agent.catalog.CatalogFailure
import io.github.playertwo1.promptlens.agent.catalog.CatalogState
import io.github.playertwo1.promptlens.agent.catalog.Discovery
import io.github.playertwo1.promptlens.agent.catalog.ModelCatalog
import io.github.playertwo1.promptlens.agent.catalog.ModelPage
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import okhttp3.Call
import java.io.IOException
import java.security.MessageDigest
import java.util.concurrent.ConcurrentHashMap

internal data class ApiKeyCatalogPolicy(
    val providerId: String,
    val keyLength: IntRange,
    val accountIdBytes: Int,
    val disconnectResult: DisconnectResult,
    val ignoreReloadIoErrors: Boolean = false,
)

internal class ApiKeyVaultOps<A>(
    val listAccounts: suspend () -> List<A>,
    val salt: suspend () -> ByteArray,
    val save: suspend (A, String) -> Unit,
    val delete: suspend (String) -> Unit,
)

internal class ApiKeyAccountMapper<A>(
    val build: (id: String, suffix: String, discovered: Discovery) -> A,
    val idOf: (A) -> String,
    val refOf: (A) -> AccountRef,
    val toAgentAccount: (A, AccountStatus) -> AgentAccount,
)

/**
 * Shared account & [ModelCatalog] lifecycle for API-key adapters (Anthropic, Gemini).
 * Coordinates vault persistence, catalog cache invalidation, in-flight call tracking,
 * and re-auth status transitions under a single [Mutex].
 */
internal class ApiKeyCatalogLifecycle<A>(
    val catalog: ModelCatalog,
    private val policy: ApiKeyCatalogPolicy,
    private val vault: ApiKeyVaultOps<A>,
    private val mapper: ApiKeyAccountMapper<A>,
    private val fetchPage: suspend (String, String?) -> ModelPage,
) {
    private val rejected: MutableSet<String> = ConcurrentHashMap.newKeySet()
    private val changes = Mutex()
    private val running = ConcurrentHashMap<String, MutableSet<Call>>()

    private val _accounts = MutableStateFlow<List<AgentAccount>>(emptyList())
    val accounts: StateFlow<List<AgentAccount>> = _accounts.asStateFlow()

    suspend fun restoreAccounts() {
        reload()
        val stored = readAccounts()
        stored.forEach { catalog.load(mapper.refOf(it)) }
    }

    suspend fun connectKey(key: String): ConnectResult = withContext(Dispatchers.IO) {
        val secret = key.trim()
        if (secret.length !in policy.keyLength || secret.any { it !in '!'..'~' }) {
            return@withContext ConnectResult.Failed(AgentFailure.ReauthRequired)
        }
        try {
            val found = ModelCatalog.discover { fetchPage(secret, it) }
            withContext(NonCancellable) {
                changes.withLock {
                    val id = computeAccountId(vault.salt(), secret, policy.accountIdBytes)
                    val account = mapper.build(id, secret.takeLast(4), found)
                    val previous = vault.listAccounts().firstOrNull { mapper.idOf(it) == id }
                    vault.save(account, secret)
                    if (previous != null && mapper.refOf(previous) != mapper.refOf(account)) {
                        catalog.invalidate(mapper.refOf(previous))
                    }
                    catalog.put(mapper.refOf(account), found.models)
                    rejected.remove(id)
                    running.remove(id)
                    reload()
                    ConnectResult.Connected(toAgentAccount(account))
                }
            }
        } catch (failure: CatalogFailure) {
            ConnectResult.Failed(failure.failure)
        } catch (_: IOException) {
            ConnectResult.Failed(AgentFailure.StorageUnavailable)
        }
    }

    suspend fun disconnect(ref: AccountRef): DisconnectResult = changes.withLock {
        if (ref.providerId != policy.providerId) return DisconnectResult.NotConnected
        val account = vault.listAccounts().firstOrNull { mapper.idOf(it) == ref.accountId }
            ?: return DisconnectResult.NotConnected
        val id = mapper.idOf(account)
        withContext(NonCancellable) {
            vault.delete(id)
            running.remove(id)?.forEach(Call::cancel)
            catalog.invalidate(mapper.refOf(account))
            rejected.remove(id)
            reload()
        }
        policy.disconnectResult
    }

    suspend fun models(ref: AccountRef): List<AgentModel> {
        if (ref.providerId != policy.providerId) throw ModelsUnavailableException(AgentFailure.Unexpected)
        val failure = when (val state = refresh(ref, force = false)) {
            is CatalogState.Loaded -> return state.models.map { AgentModel(it.id, it.name) }
            CatalogState.Empty -> return emptyList()
            is CatalogState.Offline -> AgentFailure.Offline
            is CatalogState.Failed -> state.failure
            CatalogState.Loading -> AgentFailure.Unexpected
        }
        throw ModelsUnavailableException(failure)
    }

    fun catalogState(ref: AccountRef): StateFlow<CatalogState> = catalog.state(ref)

    suspend fun refreshModels(ref: AccountRef): CatalogState = refresh(ref, force = true)

    suspend fun refresh(ref: AccountRef, force: Boolean): CatalogState = catalog.refresh(ref, force).also {
        if (it == CatalogState.Failed(AgentFailure.ReauthRequired)) markReauthRequired(ref)
    }

    fun markReauthRequired(ref: AccountRef) {
        rejected.add(ref.accountId)
        _accounts.update { list ->
            list.map { if (it.ref == ref) it.copy(status = AccountStatus.ReauthRequired) else it }
        }
    }

    fun trackCall(accountId: String, call: Call): MutableSet<Call> {
        val open = running.computeIfAbsent(accountId) { ConcurrentHashMap.newKeySet() }
        open.add(call)
        return open
    }

    fun isCallCurrent(accountId: String, call: Call): Boolean = running[accountId]?.contains(call) == true

    suspend fun reload() {
        _accounts.value = readAccounts().map(::toAgentAccount)
    }

    private suspend fun readAccounts(): List<A> = if (policy.ignoreReloadIoErrors) {
        try {
            vault.listAccounts()
        } catch (_: IOException) {
            emptyList()
        }
    } else {
        vault.listAccounts()
    }

    private fun toAgentAccount(account: A): AgentAccount {
        val status = if (mapper.idOf(account) in rejected) AccountStatus.ReauthRequired else AccountStatus.Ready
        return mapper.toAgentAccount(account, status)
    }

    companion object {
        internal fun computeAccountId(salt: ByteArray, key: String, byteCount: Int): String {
            val digest = MessageDigest.getInstance("SHA-256")
            digest.update(salt)
            return digest.digest(key.toByteArray(Charsets.UTF_8))
                .take(byteCount)
                .joinToString("") { "%02x".format(it) }
        }
    }
}
