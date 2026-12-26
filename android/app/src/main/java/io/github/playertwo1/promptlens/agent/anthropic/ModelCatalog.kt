package io.github.playertwo1.promptlens.agent.anthropic

import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AgentFailure
import io.github.playertwo1.promptlens.agent.history.Decoded
import io.github.playertwo1.promptlens.agent.history.SessionCodec
import io.github.playertwo1.promptlens.agent.history.long
import io.github.playertwo1.promptlens.agent.history.str
import io.github.playertwo1.promptlens.agent.history.versioned
import io.github.playertwo1.promptlens.agent.writeFileAtomically
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.add
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.longOrNull
import kotlinx.serialization.json.put
import java.io.File
import java.io.IOException
import java.security.MessageDigest
import kotlin.coroutines.cancellation.CancellationException

/** Versão do JSON do catálogo (contrato "catalog" das fixtures). */
const val CATALOG_SCHEMA_VERSION = 1

/** Modelo como o provedor informou. [maxTokens] e [efforts] ficam vazios quando ele não informa. */
data class CatalogModel(
    val id: String,
    val name: String,
    val maxTokens: Long? = null,
    val efforts: List<String> = emptyList(),
)

/** Lista confirmada pelo provedor para uma conta, como é gravada em disco. */
data class CatalogRecord(
    val baseUrl: String,
    val account: AccountRef,
    val fetchedAt: Long,
    val models: List<CatalogModel>,
)

/** Uma página de `GET /v1/models`. */
data class ModelPage(
    val models: List<CatalogModel>,
    val hasMore: Boolean,
    val lastId: String?,
    val organizationId: String?,
)

/** Resultado da descoberta de todas as páginas. */
data class Discovery(val models: List<CatalogModel>, val organizationId: String?)

sealed interface CatalogState {
    data object Loading : CatalogState
    data class Loaded(val models: List<CatalogModel>, val fetchedAt: Long, val stale: Boolean) : CatalogState
    data object Empty : CatalogState

    /** Sem rede. [cached] é a última lista confirmada, se houver; não serve para escolher de novo. */
    data class Offline(val cached: Loaded?) : CatalogState
    data class Failed(val failure: AgentFailure) : CatalogState
}

/** Falha da descoberta. Só carrega o tipo, nunca dados do provedor. */
class CatalogFailure(val failure: AgentFailure) : RuntimeException("Catálogo indisponível")

object CatalogCodec {
    fun encode(record: CatalogRecord): String = buildJsonObject {
        put("schema", CATALOG_SCHEMA_VERSION)
        put("provider", record.account.providerId)
        put("baseUrl", record.baseUrl)
        put("account", SessionCodec.encodeAccount(record.account))
        put("fetchedAt", record.fetchedAt)
        put(
            "models",
            buildJsonArray {
                record.models.forEach { model ->
                    add(
                        buildJsonObject {
                            put("id", model.id)
                            put("name", model.name)
                            model.maxTokens?.let { put("maxTokens", it) }
                            if (model.efforts.isNotEmpty()) {
                                put("efforts", buildJsonArray { model.efforts.forEach { add(it) } })
                            }
                        },
                    )
                }
            },
        )
    }.toString()

    fun decode(root: JsonObject): Decoded<CatalogRecord> = versioned(root, CATALOG_SCHEMA_VERSION) { obj ->
        val account = SessionCodec.decodeAccount(obj.getValue("account") as JsonObject)
        require(obj.str("provider") == account.providerId) { "provedor não confere" }
        CatalogRecord(
            baseUrl = obj.str("baseUrl"),
            account = account,
            fetchedAt = obj.long("fetchedAt"),
            models = (obj.getValue("models") as JsonArray).map { item ->
                val model = item as JsonObject
                CatalogModel(
                    id = model.str("id"),
                    name = model.str("name"),
                    maxTokens = (model["maxTokens"] as? JsonPrimitive)?.longOrNull,
                    efforts = (model["efforts"] as? JsonArray).orEmpty()
                        .mapNotNull { (it as? JsonPrimitive)?.contentOrNull },
                )
            },
        )
    }
}

/**
 * Catálogo dinâmico por provedor, base URL, conta e organização: memória mais um arquivo por chave em [dir].
 * Nenhum modelo é conhecido de antemão; sem resposta do provedor a lista não existe.
 * [invalidate] muda a época da conta, e a resposta que chegar depois é descartada.
 */
class ModelCatalog(
    private val dir: File,
    private val baseUrl: String,
    private val fetch: suspend (AccountRef, afterId: String?) -> ModelPage,
    private val clock: () -> Long = { System.currentTimeMillis() },
    private val ttlMs: Long = DEFAULT_TTL_MS,
    private val dispatcher: CoroutineDispatcher = Dispatchers.IO,
) {
    private class Slot {
        val refresh = Mutex()
        var epoch = 0
        var record: CatalogRecord? = null
        val state = MutableStateFlow<CatalogState>(CatalogState.Loading)
    }

    private val lock = Any()
    private val slots = HashMap<AccountRef, Slot>()

    private fun slot(ref: AccountRef): Slot = synchronized(lock) { slots.getOrPut(ref) { Slot() } }

    /** Começa em Loading; muda com [load], [refresh], [put] e [invalidate]. */
    fun state(ref: AccountRef): StateFlow<CatalogState> = slot(ref).state.asStateFlow()

    /** Lista em memória, sem disco nem rede. */
    fun cached(ref: AccountRef): CatalogRecord? = synchronized(lock) { slots[ref]?.record }

    /** Lista confirmada em memória ou em disco, sem rede. */
    suspend fun load(ref: AccountRef): CatalogRecord? = withContext(dispatcher) {
        val slot = slot(ref)
        synchronized(lock) {
            slot.record ?: readFile(ref)?.also {
                slot.record = it
                slot.state.value = stateOf(it)
            }
        }
    }

    /** Devolve o cache válido ou, com [force] ou cache vencido, pergunta ao provedor. */
    suspend fun refresh(ref: AccountRef, force: Boolean = false): CatalogState {
        val slot = slot(ref)
        return slot.refresh.withLock {
            // Lida já na vez de buscar: quem esperou na fila aproveita a lista que uma conexão acabou de gravar.
            val epoch = synchronized(lock) { slot.epoch }
            val cached = load(ref)
            val before = synchronized(lock) {
                if (slot.epoch != epoch) return@withLock DISCARDED
                if (!force && cached != null && !isStale(cached)) {
                    return@withLock stateOf(cached).also { slot.state.value = it }
                }
                slot.state.value.also { slot.state.value = CatalogState.Loading }
            }
            var record: CatalogRecord? = null
            val failed: CatalogState? = try {
                val found = discover { fetch(ref, it) }
                record = CatalogRecord(baseUrl, ref, clock(), found.models)
                null
            } catch (cancelled: CancellationException) {
                synchronized(lock) { if (slot.epoch == epoch) slot.state.value = before }
                throw cancelled
            } catch (failure: CatalogFailure) {
                if (failure.failure == AgentFailure.Offline) {
                    CatalogState.Offline(cached?.let { CatalogState.Loaded(it.models, it.fetchedAt, isStale(it)) })
                } else {
                    CatalogState.Failed(failure.failure)
                }
            }
            withContext(dispatcher) {
                synchronized(lock) {
                    if (slot.epoch != epoch) return@synchronized DISCARDED
                    val next = record?.let { store(slot, it) } ?: failed!!
                    slot.state.value = next
                    next
                }
            }
        }
    }

    /** Grava uma lista recém-obtida (conexão) e descarta buscas anteriores ainda em voo. */
    suspend fun put(ref: AccountRef, models: List<CatalogModel>) = withContext(dispatcher) {
        val slot = slot(ref)
        synchronized(lock) {
            slot.epoch++
            slot.state.value = store(slot, CatalogRecord(baseUrl, ref, clock(), models))
        }
    }

    /** Marca a lista como vencida: a próxima leitura de modelos pergunta de novo ao provedor. */
    suspend fun expire(ref: AccountRef) = withContext(dispatcher) {
        val slot = slot(ref)
        synchronized(lock) {
            val record = slot.record ?: return@synchronized
            slot.state.value = store(slot, record.copy(fetchedAt = 0L))
        }
    }

    suspend fun invalidate(ref: AccountRef) = withContext(dispatcher) {
        val slot = slot(ref)
        synchronized(lock) {
            slot.epoch++
            slot.record = null
            slot.state.value = CatalogState.Loading
            file(ref).delete()
            Unit
        }
    }

    fun isStale(record: CatalogRecord): Boolean = clock() - record.fetchedAt !in 0 until ttlMs

    private fun stateOf(record: CatalogRecord): CatalogState = if (record.models.isEmpty() && !isStale(record)) {
        CatalogState.Empty
    } else {
        CatalogState.Loaded(record.models, record.fetchedAt, isStale(record))
    }

    // Chamado com o lock. O arquivo é só cache: falha de disco mantém a lista em memória.
    private fun store(slot: Slot, record: CatalogRecord): CatalogState {
        slot.record = record
        try {
            writeFileAtomically(file(record.account), CatalogCodec.encode(record).toByteArray(Charsets.UTF_8))
        } catch (ignored: IOException) {
            file(record.account).delete()
        }
        return stateOf(record)
    }

    private fun readFile(ref: AccountRef): CatalogRecord? {
        val text = try {
            file(ref).takeIf { it.exists() }?.readText() ?: return null
        } catch (unreadable: IOException) {
            return null
        }
        val decoded = SessionCodec.parse(text)?.let(CatalogCodec::decode) as? Decoded.Ok ?: return null
        return decoded.value.takeIf { it.account == ref && it.baseUrl == baseUrl }
    }

    private fun file(ref: AccountRef): File {
        val key = listOf(ref.providerId, baseUrl, ref.accountId, ref.organizationId.orEmpty()).joinToString("\n")
        val digest = MessageDigest.getInstance("SHA-256").digest(key.toByteArray(Charsets.UTF_8))
        return File(dir, digest.take(16).joinToString("") { "%02x".format(it) } + ".json")
    }

    companion object {
        const val DEFAULT_TTL_MS = 24L * 60 * 60 * 1000
        const val MAX_PAGES = 20

        /** Resposta tardia: a conta foi desconectada ou reconectada durante a busca. */
        private val DISCARDED = CatalogState.Failed(AgentFailure.Unexpected)

        /**
         * Percorre as páginas, sem repetir ID e na ordem do provedor. Cursor ausente ou repetido e
         * mais de [MAX_PAGES] páginas são erro: uma lista pela metade não é confirmada.
         */
        suspend fun discover(page: suspend (afterId: String?) -> ModelPage): Discovery {
            val found = LinkedHashMap<String, CatalogModel>()
            val cursors = HashSet<String>()
            var after: String? = null
            var organization: String? = null
            repeat(MAX_PAGES) {
                val next = page(after)
                organization = organization ?: next.organizationId
                next.models.forEach { if (it.id !in found) found[it.id] = it }
                if (!next.hasMore) return Discovery(found.values.toList(), organization)
                after = next.lastId?.takeIf { it.isNotBlank() && cursors.add(it) }
                    ?: throw CatalogFailure(AgentFailure.Unexpected)
            }
            throw CatalogFailure(AgentFailure.Unexpected)
        }
    }
}
