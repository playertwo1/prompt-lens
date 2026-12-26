package io.github.playertwo1.promptlens.agent.autonomy

import io.github.playertwo1.promptlens.agent.AccountRef
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import org.junit.Assert
import java.util.concurrent.atomic.AtomicInteger

val ACCOUNT_A = AccountRef("simulado", "conta-a")
val ACCOUNT_B = AccountRef("simulado", "conta-b")
const val PROJECT = "atlas"

/** Pedido de teste. O hash dos argumentos é calculado dentro de [ActionRequest], como em produção. */
fun request(
    kind: ActionKind,
    session: String = "s1",
    account: AccountRef = ACCOUNT_A,
    project: String? = PROJECT,
    target: String = "src/Search.kt",
    arguments: String = "filters = state.filters",
    revision: String = "r1",
    requested: Boolean = true,
    presentation: ActionPresentation? = presentation(kind.name),
    available: Boolean = true,
): ActionRequest = ActionRequest(
    sessionId = session,
    account = account,
    projectId = project,
    kind = kind,
    target = target,
    targetRevision = revision,
    requestedByUser = requested,
    arguments = arguments,
    presentation = presentation,
    available = available,
)

/** Identidade derivada do pedido de teste (a identidade só existe dentro de uma requisição). */
fun identity(
    kind: ActionKind,
    session: String = "s1",
    account: AccountRef = ACCOUNT_A,
    project: String? = PROJECT,
    target: String = "src/Search.kt",
    arguments: String = "filters = state.filters",
    revision: String = "r1",
    requested: Boolean = true,
): ActionIdentity = request(kind, session, account, project, target, arguments, revision, requested).identity

fun presentation(title: String = "Editar arquivo") = ActionPresentation(title, "src/Search.kt", "- a\n+ b", "Altera 1 arquivo")

/** Barreira de teste sobre o escopo de teste: os efeitos rodam no mesmo agendador do teste (determinístico). */
fun TestScope.newBarrier(
    executor: EffectExecutor,
    mode: AutonomyMode,
    session: String = "s1",
    account: AccountRef = ACCOUNT_A,
    projects: Set<String> = setOf(PROJECT),
    standing: () -> AccountStanding = { AccountStanding.Usable },
): EffectBarrier {
    val counter = AtomicInteger()
    return EffectBarrier(
        sessionId = session,
        account = account,
        executor = executor,
        scope = this,
        dispatcher = StandardTestDispatcher(testScheduler),
        initialMode = mode,
        grant = ScopeGrant(account, projects),
        standing = standing,
        newId = { "$session-e${counter.incrementAndGet()}" },
    )
}

/** Mapa em memória no lugar de SharedPreferences. */
class MemoryStore : KeyValueStore {
    val values = LinkedHashMap<String, String>()
    override fun get(key: String): String? = values[key]
    override fun put(key: String, value: String) {
        values[key] = value
    }
    override fun remove(key: String) {
        values.remove(key)
    }
    override fun keys(): Set<String> = values.keys.toSet()
}

/**
 * Executor SIMULADO, só de teste: nenhuma ferramenta real, nenhum arquivo, nenhuma rede. Conta cada execução
 * por id, guarda a [ActionRequest] recebida e confere a revisão do alvo como o executor real deve fazer.
 * [holdNext] segura a próxima execução em voo (suspensa, sem prender thread) até [letGo] ou [cancel].
 */
class SimulatedEffectExecutor(override val supportsCancel: Boolean = false) : EffectExecutor {
    private val lock = Any()
    private val log = ArrayList<String>()
    private val cancels = ArrayList<String>()
    private val received = ArrayList<ActionRequest>()
    private val threads = ArrayList<String>()
    private val revisions = HashMap<String, String>()
    private var pendingHold: CompletableDeferred<Unit>? = null
    private var enteredSignal = CompletableDeferred<Unit>()
    private var inFlight: CompletableDeferred<Unit>? = null

    @Volatile var result: EffectResult = EffectResult.Succeeded

    @Volatile var failWith: RuntimeException? = null

    val executedIds: List<String> get() = synchronized(lock) { log.toList() }
    val executions: Int get() = synchronized(lock) { log.size }
    val cancelRequests: List<String> get() = synchronized(lock) { cancels.toList() }
    val receivedRequests: List<ActionRequest> get() = synchronized(lock) { received.toList() }
    val executionThreads: List<String> get() = synchronized(lock) { threads.toList() }

    fun countOf(id: String): Int = synchronized(lock) { log.count { it == id } }

    /** Muda a revisão do alvo, como uma mudança feita fora do app. */
    fun changeRevision(target: String, revision: String) = synchronized(lock) { revisions[target] = revision }

    /** A próxima execução entra e fica suspensa até [letGo]. */
    fun holdNext() = synchronized(lock) {
        pendingHold = CompletableDeferred()
        enteredSignal = CompletableDeferred()
    }

    suspend fun awaitEntered() {
        val entered = synchronized(lock) { enteredSignal }
        entered.await()
    }

    fun letGo() {
        val hold = synchronized(lock) { inFlight }
        hold?.complete(Unit)
    }

    override suspend fun execute(effectId: String, request: ActionRequest): EffectResult {
        // Comparar e trocar: conferir a revisão e registrar o envio é um bloco só, sob o mesmo lock.
        val hold = synchronized(lock) {
            val current = revisions[request.identity.target] ?: "r1"
            if (current != request.identity.targetRevision) return EffectResult.Stale
            log += effectId
            received += request
            threads += Thread.currentThread().name
            pendingHold?.also {
                pendingHold = null
                inFlight = it
                enteredSignal.complete(Unit)
            }
        }
        hold?.await()
        failWith?.let { throw it }
        return result
    }

    override suspend fun cancel(effectId: String) {
        val hold = synchronized(lock) {
            cancels += effectId
            result = EffectResult.Cancelled
            inFlight
        }
        hold?.complete(Unit)
    }
}

// Asserções mínimas: o projeto usa JUnit puro, sem kotlin-test.
fun assertEquals(expected: Any?, actual: Any?, message: String = "") = Assert.assertEquals(message, expected, actual)

fun assertTrue(value: Boolean, message: String = "") = Assert.assertTrue(message, value)

fun assertFalse(value: Boolean, message: String = "") = Assert.assertFalse(message, value)

fun assertNull(value: Any?, message: String = "") = Assert.assertNull(message, value)

fun <T : Any> assertNotNull(value: T?): T {
    Assert.assertNotNull(value)
    return value!!
}
