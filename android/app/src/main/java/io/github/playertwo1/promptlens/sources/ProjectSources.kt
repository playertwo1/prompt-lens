package io.github.playertwo1.promptlens.sources

import android.content.Intent
import io.github.playertwo1.promptlens.agent.AccountRef
import java.io.IOException
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicLong
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** Documento devolvido pelo seletor oficial, ainda não vinculado. */
data class DriveChoice(val item: RemoteItem?, val fileId: String, val state: SourceState, val selected: Boolean) {
    val linkable: Boolean get() = state == SourceState.Ok && item != null
}

enum class DriveFailure { NotConfigured, Unavailable, Offline, NothingPicked, WrongAccount, SaveFailed, Unexpected }

enum class DriveDisconnect { Done, Unconfirmed, NotSaved }

/** Resultado de procurar uma revisão mais nova de um arquivo do GitHub. */
sealed interface SourceUpdate {
    data object Current : SourceUpdate
    data object BranchGone : SourceUpdate
    data class FileGone(val commit: String) : SourceUpdate
    data class Failed(val state: SourceState) : SourceUpdate
    data class Available(val commit: String, val text: String) : SourceUpdate {
        override fun toString(): String = "Available(commit=$commit)"
    }
}

/** Pedido de consentimento em aberto. A tela o guarda, então a conta esperada sobrevive à morte do processo. */
internal data class DriveTicket(val instance: String, val serial: Long, val reconnect: String?) {
    fun encode(): String = listOf(instance, serial, reconnect.orEmpty()).joinToString("|")

    companion object {
        fun parse(text: String): DriveTicket? {
            val parts = text.split('|', limit = 3)
            val serial = parts.getOrNull(1)?.toLongOrNull() ?: return null
            return parts.getOrNull(2)?.let { DriveTicket(parts[0], serial, it.ifEmpty { null }) }
        }
    }
}

/** Etapa da conexão com o Drive. Vive no processo: girar a tela não perde a escolha. */
sealed interface DriveFlow {
    data object Idle : DriveFlow

    /** Falando com o Google. [prompt] preenchido pede que a tela abra o consentimento uma vez. */
    data class Working(val projectId: String, val prompt: ConsentPrompt? = null, val ticket: String? = null) : DriveFlow
    data class Choosing(val projectId: String, val account: DriveAccount, val choices: List<DriveChoice>) : DriveFlow
    data class Failed(val projectId: String, val reason: DriveFailure) : DriveFlow
}

/**
 * Fontes remotas dos projetos: conexão com o Drive, vínculos, leitura e revogação. Vincular não envia nada:
 * o conteúdo só sai do aparelho como trecho escolhido, e [check] confirma o acesso antes de cada envio.
 */
class ProjectSources(
    private val scope: CoroutineScope,
    private val store: SourceStore,
    private val cache: SourceCache,
    private val accounts: DriveAccounts,
    private val authorizer: DriveAuthorizer,
    private val driveClient: (token: suspend (Boolean) -> String?) -> DriveClient,
    private val github: GitHubAccess? = null,
    /** Fontes cujo acesso acabou: quem guarda rascunhos retira os trechos delas. */
    private val onBlocked: (Set<String>) -> Unit = {},
    private val newId: () -> String = { UUID.randomUUID().toString() },
    private val clock: () -> Long = { System.currentTimeMillis() },
    private val io: CoroutineDispatcher = Dispatchers.IO,
) : SourceGate {
    val state: StateFlow<SourceStoreState> = store.state

    private val _flow = MutableStateFlow<DriveFlow>(DriveFlow.Idle)
    val flow: StateFlow<DriveFlow> = _flow.asStateFlow()

    private val _driveAccounts = MutableStateFlow<List<DriveAccount>>(emptyList())
    val driveAccounts: StateFlow<List<DriveAccount>> = _driveAccounts.asStateFlow()

    /** Último estado conhecido por fonte, para a lista avisar sem abrir cada documento. */
    private val _health = MutableStateFlow<Map<String, SourceState>>(emptyMap())
    val health: StateFlow<Map<String, SourceState>> = _health.asStateFlow()

    /** Tokens curtos, só em memória. O Google Play Services renova. */
    private val tokens = ConcurrentHashMap<AccountRef, String>()
    private val epochs = ConcurrentHashMap<AccountRef, Long>()
    private var job: Job? = null
    private val instance = UUID.randomUUID().toString()
    private val serial = AtomicLong()
    @Volatile private var request: DriveTicket? = null

    private val reader = SourceReader(
        remote = { source ->
            when (source.kind) {
                SourceKind.Drive -> clientFor(source.account)
                SourceKind.GitHub -> github?.client(source.account)
            }
        },
        cache = cache,
        store = store,
        currentEpoch = ::epochOf,
        nowMs = clock,
    )

    init {
        scope.launch { reloadAccounts() }
    }

    /** Abre o consentimento e o seletor oficial. [reconnect] mantém a conta e só oferece os documentos já vinculados. */
    fun connect(projectId: String, reconnect: AccountRef? = null) {
        val ticket = DriveTicket(instance, serial.incrementAndGet(), reconnect?.accountId)
        request = ticket
        start(projectId) { ask(projectId, reconnect, ticket) }
    }

    private suspend fun ask(projectId: String, reconnect: AccountRef?, ticket: DriveTicket) {
        val email = reconnect?.let { ref -> accounts.all().firstOrNull { it.ref == ref }?.email }
        val linked = if (reconnect == null) emptyList() else store.state.value.sources.filter { it.account == reconnect }.map { it.itemId }.distinct()
        handle(projectId, authorizer.pick(email, linked), ticket)
    }

    /** A tela já abriu o consentimento: não abrir de novo ao girar. */
    fun promptShown() = _flow.update { if (it is DriveFlow.Working) it.copy(prompt = null) else it }

    /**
     * Resposta da tela do Google. [projectId] e [ticket] vêm da tela porque o processo pode ter morrido no meio.
     * Um pedido deste processo que já foi cancelado ou respondido não vale mais.
     */
    fun finish(projectId: String, data: Intent?, ticket: String?) {
        val answered = ticket?.let(DriveTicket::parse) ?: return
        if (answered.instance == instance && answered != request) return
        request = null
        start(projectId) { handle(projectId, authorizer.finish(data), answered) }
    }

    fun toggle(fileId: String) = _flow.update { flow ->
        if (flow !is DriveFlow.Choosing) return@update flow
        flow.copy(choices = flow.choices.map { if (it.fileId == fileId && it.linkable) it.copy(selected = !it.selected) else it })
    }

    fun cancelFlow() {
        request = null
        job?.cancel()
        _flow.value = DriveFlow.Idle
    }

    /** Vincula os documentos marcados. Um documento já vinculado ao projeto mantém o mesmo vínculo. */
    fun linkChosen() {
        val chosen = _flow.value as? DriveFlow.Choosing ?: return
        start(chosen.projectId) {
            val account = chosen.account.ref
            val saved = link(
                chosen.choices.filter { it.selected && it.linkable }.map { choice ->
                    val item = checkNotNull(choice.item)
                    val existing = store.listFor(chosen.projectId).firstOrNull { it.account == account && it.itemId == choice.fileId }
                    SourceRef(
                        id = existing?.id ?: newId(),
                        projectId = chosen.projectId,
                        kind = SourceKind.Drive,
                        account = account,
                        itemId = choice.fileId,
                        name = item.name,
                        revision = item.effectiveRevision,
                        mimeType = item.mimeType,
                        linkedAt = existing?.linkedAt ?: clock(),
                        readAt = existing?.readAt,
                    )
                },
            )
            _flow.value = if (saved) DriveFlow.Idle else DriveFlow.Failed(chosen.projectId, DriveFailure.SaveFailed)
        }
    }

    /** Lê a fonte na origem. Sem rede, só entrega a cópia quando [allowStale] vem de uma escolha da pessoa. */
    suspend fun read(source: SourceRef, allowStale: Boolean = false): SourceReadResult = withContext(io) {
        val epoch = epochOf(source.account)
        val result = reader.read(source, allowStale)
        if (!result.discarded) settle(source, result.state, epoch)
        result
    }

    /** Compara a revisão vinculada com o começo atual da branch. Nada muda até [approveUpdate]. */
    suspend fun findUpdate(source: SourceRef): SourceUpdate = withContext(io) {
        val client = github?.client(source.account)
        val repoId = source.itemId.toLongOrNull()
        val branch = source.branch
        val path = source.path
        if (client == null || repoId == null || branch == null || path == null) {
            return@withContext SourceUpdate.Failed(SourceState.Unsupported)
        }
        val epoch = epochOf(source.account)
        // O repositório responde primeiro: só assim um 404 seguinte quer dizer "a branch não existe mais".
        val access = when (val repo = client.repository(repoId)) {
            is RemoteResult.Ok -> if (repo.value.canRead) SourceState.Ok else SourceState.NoAccess
            is RemoteResult.Failure -> repo.state
        }
        if (access != SourceState.Ok) {
            settle(source, access, epoch)
            return@withContext SourceUpdate.Failed(access)
        }
        val commit = when (val head = client.head(repoId, branch)) {
            is RemoteResult.Ok -> head.value
            is RemoteResult.Failure -> {
                if (head.state == SourceState.Removed) return@withContext SourceUpdate.BranchGone
                settle(source, head.state, epoch)
                return@withContext SourceUpdate.Failed(head.state)
            }
        }
        if (commit == source.revision) return@withContext SourceUpdate.Current
        when (val text = client.file(repoId, path, commit)) {
            is RemoteResult.Ok -> SourceUpdate.Available(commit, text.value.text)
            is RemoteResult.Failure -> when (text.state) {
                SourceState.Removed -> SourceUpdate.FileGone(commit)
                // O arquivo novo ficar ilegível não encerra o acesso à revisão atual.
                SourceState.NoAccess -> SourceUpdate.Failed(SourceState.NoAccess)
                else -> {
                    settle(source, text.state, epoch)
                    SourceUpdate.Failed(text.state)
                }
            }
        }
    }

    /** A pessoa aprovou a nova revisão. Falso também quando o vínculo mudou depois da comparação. Trechos já no rascunho continuam com a revisão em que foram lidos. */
    suspend fun approveUpdate(source: SourceRef, commit: String): Boolean = withContext(io) {
        var replaced = false
        saving {
            replaced = reader.exclusive {
                store.replace(source.projectId, source.id, source.copy(revision = commit, readAt = null), expectedRevision = source.revision)
            }
        } && replaced
    }

    /** Retira o vínculo, a cópia e os trechos em rascunho. O documento original não é tocado. */
    suspend fun unlink(source: SourceRef): Boolean = withContext(io) {
        val removed = saving {
            reader.exclusive {
                store.unlink(source.projectId, source.id)
                cache.purge(source)
            }
        }
        if (removed) {
            _health.update { it - source.id }
            onBlocked(setOf(source.id))
        }
        removed
    }

    /** O projeto foi esquecido: os vínculos dele vão junto. */
    fun forgetProject(projectId: String) {
        scope.launch(io) {
            val linked = store.listFor(projectId)
            // Mesmo que o disco recuse a gravação, nada desse projeto continua pronto para envio.
            linked.forEach(cache::purge)
            onBlocked(linked.map { it.id }.toSet())
            linked.forEach { unlink(it) }
        }
    }

    /** Desconecta a conta neste aparelho e pede a revogação ao Google. Sair da tela não deixa isso pela metade. */
    suspend fun disconnect(account: DriveAccount): DriveDisconnect = withContext(io + NonCancellable) {
        val running = job
        cancelFlow()
        // Uma conexão em andamento não pode salvar a conta de novo depois daqui.
        running?.join()
        endAccount(account.ref)
        val removed = saving { accounts.remove(account.id) }
        reloadAccounts()
        tokens.remove(account.ref)?.let { authorizer.clear(it) }
        val confirmed = authorizer.revoke(account.email)
        when {
            !removed -> DriveDisconnect.NotSaved
            !confirmed -> DriveDisconnect.Unconfirmed
            else -> DriveDisconnect.Done
        }
    }

    /** Nada desta conta sai mais do aparelho: cópias apagadas, trechos retirados e respostas em voo ignoradas. */
    fun endAccount(account: AccountRef, expectedEpoch: Long? = null) {
        val ended = reader.exclusive {
            if (expectedEpoch != null && epochOf(account) != expectedEpoch) return@exclusive false
            nextEpoch(account)
            cache.markAccountRevoked(account)
            true
        }
        if (!ended) return
        val affected = store.state.value.sources.filter { it.account == account }.map { it.id }.toSet()
        _health.update { current -> current + affected.associateWith { SourceState.ReauthRequired } }
        onBlocked(affected)
    }

    /** Nova autorização explícita: a próxima leitura confirma cada item na origem. */
    fun accountRestored(account: AccountRef) {
        val linked = store.state.value.sources.filter { it.account == account }
        reader.exclusive {
            nextEpoch(account)
            linked.forEach(cache::clearRevoked)
        }
        _health.update { it - linked.map(SourceRef::id).toSet() }
    }

    internal fun epochOf(account: AccountRef): Long = epochs[account] ?: 0L

    private fun nextEpoch(account: AccountRef) = epochs.merge(account, 1L, Long::plus)

    /** Grava vínculos já escolhidos pela pessoa. Falso quando o aparelho não conseguiu salvar. */
    suspend fun link(refs: List<SourceRef>): Boolean = withContext(io) {
        saving {
            refs.forEach { source ->
                store.link(source)
                cache.clearRevoked(source)
                noteHealth(source.id, SourceState.Ok)
            }
        }
    }

    override suspend fun check(attachmentIds: List<String>): SourceCheck = withContext(io) {
        val parsed = buildList {
            for (id in attachmentIds) {
                val attachment = SourceAttachmentId.parse(id)
                if (attachment != null) {
                    add(attachment)
                } else if (SourceAttachmentId.isSourceAttachment(id)) {
                    return@withContext SourceCheck.Blocked
                }
            }
        }
        val used = parsed.groupBy { it.sourceId }
        coroutineScope {
            used.map { (sourceId, ids) -> async { checkOne(sourceId, ids.all { it.staleAccepted }) } }.awaitAll()
        }.maxOrNull() ?: SourceCheck.Ok
    }

    private suspend fun checkOne(sourceId: String, staleAccepted: Boolean): SourceCheck {
        val source = store.state.value.sources.firstOrNull { it.id == sourceId }
        if (source == null) {
            onBlocked(setOf(sourceId))
            return SourceCheck.Blocked
        }
        val epoch = epochOf(source.account)
        val state = reader.check(source)
        settle(source, state, epoch)
        return when {
            state == SourceState.Ok -> SourceCheck.Ok
            state.endsAccess() -> SourceCheck.Blocked
            state is SourceState.Offline && staleAccepted && cache.get(source) != null -> SourceCheck.Ok
            else -> SourceCheck.Unconfirmed
        }
    }

    /**
     * O acesso é da conta ao item: quando acaba, vale para todos os projetos que vinculam o mesmo item. Uma
     * credencial recusada vale para a conta inteira.
     */
    private fun settle(source: SourceRef, state: SourceState, epoch: Long) {
        if (state == SourceState.Failed(reason = SourceReader.EPOCH_CHANGED) || epochOf(source.account) != epoch) return
        if (state == SourceState.ReauthRequired) return endAccount(source.account, expectedEpoch = epoch)
        if (!state.endsAccess()) {
            noteHealth(source.id, state)
            return
        }
        val same = store.state.value.sources.filter {
            it.account == source.account && it.itemId == source.itemId && it.path == source.path
        }
        val purged = reader.exclusive {
            if (epochOf(source.account) != epoch) return@exclusive false
            same.forEach(cache::purge)
            true
        }
        if (!purged) return
        same.forEach { noteHealth(it.id, state) }
        onBlocked(same.mapTo(mutableSetOf(source.id)) { it.id })
    }

    private fun noteHealth(sourceId: String, state: SourceState) = _health.update { it + (sourceId to state) }

    private suspend fun handle(projectId: String, auth: DriveAuth, ticket: DriveTicket) {
        _flow.value = when (auth) {
            is DriveAuth.NeedsUser -> DriveFlow.Working(projectId, auth.prompt, ticket.encode())
            is DriveAuth.Granted -> granted(projectId, auth, ticket.reconnect)
            DriveAuth.Cancelled -> DriveFlow.Idle
            DriveAuth.NotConfigured -> DriveFlow.Failed(projectId, DriveFailure.NotConfigured)
            DriveAuth.Offline -> DriveFlow.Failed(projectId, DriveFailure.Offline)
            DriveAuth.Unavailable -> DriveFlow.Failed(projectId, DriveFailure.Unavailable)
        }
    }

    private suspend fun granted(projectId: String, auth: DriveAuth.Granted, wanted: String?): DriveFlow {
        val client = driveClient { force -> auth.token.takeUnless { force } }
        val user = when (val result = client.user()) {
            is RemoteResult.Ok -> result.value
            is RemoteResult.Failure -> return DriveFlow.Failed(
                projectId,
                if (result.state.isConnection()) DriveFailure.Offline else DriveFailure.Unexpected,
            )
        }
        val account = DriveAccount(user.id, user.name, user.email)
        if (wanted != null && wanted != account.id) return DriveFlow.Failed(projectId, DriveFailure.WrongAccount)
        currentCoroutineContext().ensureActive()
        if (!saving { accounts.save(account) }) return DriveFlow.Failed(projectId, DriveFailure.SaveFailed)
        tokens[account.ref] = auth.token
        reloadAccounts()
        accountRestored(account.ref)
        if (auth.pickedIds.isEmpty()) {
            return if (wanted != null) DriveFlow.Idle else DriveFlow.Failed(projectId, DriveFailure.NothingPicked)
        }
        val choices = coroutineScope {
            auth.pickedIds.map { id -> async { choice(client, id) } }.awaitAll()
        }
        return DriveFlow.Choosing(projectId, account, choices)
    }

    private suspend fun choice(client: DriveClient, fileId: String): DriveChoice =
        when (val result = client.metadata(fileId)) {
            is RemoteResult.Failure -> DriveChoice(null, fileId, result.state, selected = false)
            is RemoteResult.Ok -> {
                val item = result.value
                val state = when {
                    item.trashed -> SourceState.Removed
                    !item.canDownload -> SourceState.NoAccess
                    !DriveClient.isReadable(item.mimeType) -> SourceState.Unsupported
                    else -> SourceState.Ok
                }
                DriveChoice(item, fileId, state, selected = state == SourceState.Ok)
            }
        }

    /** Token da conta: o da memória, ou um novo sem tela. Nulo = só a pessoa pode reautorizar. */
    private fun clientFor(account: AccountRef): DriveClient = driveClient { force ->
        if (force) tokens.remove(account)?.let { authorizer.clear(it) }
        tokens[account] ?: run {
            val email = accounts.all().firstOrNull { it.ref == account }?.email
            val startedAt = epochOf(account)
            when (val auth = email?.let { authorizer.silent(it) }) {
                null, is DriveAuth.NeedsUser, DriveAuth.Cancelled -> null
                is DriveAuth.Granted -> auth.token.also { if (epochOf(account) == startedAt) tokens[account] = it }
                DriveAuth.Offline -> throw TokenOfflineException()
                DriveAuth.NotConfigured, DriveAuth.Unavailable ->
                    throw IOException("o Google não confirmou o acesso agora")
            }
        }
    }

    private fun start(projectId: String, block: suspend () -> Unit) {
        job?.cancel()
        _flow.value = DriveFlow.Working(projectId)
        job = scope.launch(io) { block() }
    }

    private suspend fun reloadAccounts() {
        try {
            _driveAccounts.value = accounts.all()
        } catch (_: IOException) {
            // Cofre fora do ar: a lista fica como estava e a próxima leitura tenta de novo.
        }
    }

    private suspend fun saving(block: suspend () -> Unit): Boolean = try {
        block()
        true
    } catch (_: IOException) {
        false
    } catch (_: SourceStoreReadOnlyException) {
        false
    }
}

/** A origem negou o uso: nada desta fonte pode sair do aparelho. */
fun SourceState.endsAccess(): Boolean = when (this) {
    SourceState.Revoked, SourceState.Removed, SourceState.NoAccess, SourceState.ReauthRequired -> true
    else -> false
}

/** A resposta não chegou, com ou sem rede confirmada. */
internal fun SourceState.isConnection(): Boolean =
    this is SourceState.Offline || (this is SourceState.Failed && reason == RemoteHttp.NETWORK)
