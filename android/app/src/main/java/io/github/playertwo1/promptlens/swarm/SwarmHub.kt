package io.github.playertwo1.promptlens.swarm

import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AgentEvent
import io.github.playertwo1.promptlens.agent.AgentRequest
import io.github.playertwo1.promptlens.core.SwarmPromptDraft
import io.github.playertwo1.promptlens.core.containsSecret
import io.github.playertwo1.promptlens.sources.SourceAttachmentId
import io.github.playertwo1.promptlens.sources.SourceCheck
import io.github.playertwo1.promptlens.sources.SourceGate
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap

/** Plano em montagem. Vive só na memória até a pessoa iniciar. */
data class SwarmDraft(
    val plan: SwarmPlan,
    /** Conta da conversa de origem: mandar o contexto para outra conta pede consentimento. */
    val originAccount: AccountRef? = null,
    val isPrivate: Boolean = false,
    /** Contas aceitas pela pessoa para receber o contexto. Outra conta no plano pede de novo. */
    val consented: Set<AccountRef> = emptySet(),
    /** Nomes dos anexos que ficaram de fora porque os dados sensíveis não puderam ser ocultados. */
    val leftOut: List<String> = emptyList(),
) {
    /** Contas que receberiam contexto vindo de outra conta ou repassado entre elas. */
    fun transfers(): Set<AccountRef> {
        val accounts = plan.accounts()
        return if (accounts.size > 1 || (originAccount != null && accounts.any { it != originAccount })) {
            accounts
        } else {
            emptySet()
        }
    }

    fun needsConsent(): Boolean = !consented.containsAll(transfers())
}

enum class SwarmStart {
    InvalidPlan,
    NeedsConsent,
    AccountUnavailable,
    SourceBlocked,
    MaskFailed,
    VariantConflict,
    VariantOutdated,
}

/**
 * Execuções do enxame: uma por [SwarmEngine], guardadas no aparelho, menos as privadas. Nada volta a rodar
 * sozinho depois que o processo morre. Seguro para uso com [scope] em dispatcher de fundo e comandos da UI.
 */
class SwarmHub(
    private val scope: CoroutineScope,
    private val store: SwarmRunStore,
    private val send: (AgentRequest) -> Flow<AgentEvent>,
    private val isUsable: (AccountRef) -> Boolean,
    private val sourceGate: SourceGate = SourceGate.Open,
    private val redact: (String) -> String,
    private val clock: () -> Long = { System.currentTimeMillis() },
    private val ids: () -> String = { UUID.randomUUID().toString() },
    private val io: CoroutineDispatcher = Dispatchers.IO,
    private val isRetired: (AccountRef, String) -> Boolean = { _, _ -> false },
    private val promptDraftStore: SwarmPromptDraftStore? = null,
    private val promptDraftDebounceMs: Long = DEFAULT_PROMPT_DRAFT_DEBOUNCE_MS,
) {
    private class Entry(val engine: SwarmEngine, val watcher: Job)

    private val hubLock = Any()
    private val entries = HashMap<String, Entry>()
    private val privateIds = HashSet<String>()

    @Volatile
    private var baseRoutineLookup: (String) -> RoutineSpec? = { id -> if (id == PILOT_ROUTINE_ID) pilotRoutine() else null }

    /** Define o resolvedor da rotina base atual (padrão: piloto embutido). */
    fun setBaseRoutine(lookup: (String) -> RoutineSpec?) {
        baseRoutineLookup = lookup
    }

    /** Projeto aberto agora. Vale para retomar, repetir, responder, pedir outra rodada e atualizar o rascunho. */
    @Volatile
    var project: SwarmProject? = null
        set(value) {
            val changed = field != value
            field = value
            if (changed) syncDraftProject(value)
        }

    /** Sincroniza o projeto do plano em montagem e recalcula a rotina pela decisão única do núcleo. */
    fun syncDraftProject(project: SwarmProject?) {
        _draft.update { current ->
            if (current == null) return@update null
            if (current.plan.projectId == project?.id && current.plan.projectName == project?.name) {
                return@update current
            }
            current.copy(plan = current.plan.withProject(project, _variants.value, baseRoutineLookup))
        }
    }

    /** Lido também na thread de gravação. */
    private val deleted: MutableSet<String> = ConcurrentHashMap.newKeySet()

    /** Fontes perdidas antes de as execuções guardadas serem lidas; o texto delas sai na leitura. */
    private val droppedEarly = HashSet<String>()

    private val _runs = MutableStateFlow<Map<String, SwarmRun>>(emptyMap())
    val runs: StateFlow<Map<String, SwarmRun>> = _runs.asStateFlow()

    private val _draft = MutableStateFlow<SwarmDraft?>(null)
    val draft: StateFlow<SwarmDraft?> = _draft.asStateFlow()

    /**
     * Rascunho do Criador de Prompts de Enxame ligado ao `plan.id`.
     * Rascunhos privados e `contextNotes` (anexos/conversas) nunca vão para `SavedStateHandle` nem para o disco.
     */
    private val _promptDraft = MutableStateFlow<Pair<String, SwarmPromptDraft>?>(null)
    val promptDraft: StateFlow<Pair<String, SwarmPromptDraft>?> = _promptDraft.asStateFlow()

    @Volatile
    private var persistedPromptDraft: SwarmPromptDraft? = null

    private val promptDraftLock = Mutex()
    private val promptDraftSlotLock = Any()
    private var pendingPromptDraft: SwarmPromptDraft? = null
    private var hasPendingPromptDraft = false
    private var promptDraftRevision = 0L
    private var promptDraftDebounceJob: Job? = null

    private val _unreadable = MutableStateFlow(0)

    /** Execuções guardadas que esta versão não conseguiu ler. Continuam no aparelho. */
    val unreadable: StateFlow<Int> = _unreadable.asStateFlow()

    private val _loaded = MutableStateFlow(false)
    val loaded: StateFlow<Boolean> = _loaded.asStateFlow()

    private val _variants = MutableStateFlow<List<RoutineVariant>>(emptyList())

    /** Variantes locais de rotina por projeto (S18), guardadas separadas das rotinas. */
    val variants: StateFlow<List<RoutineVariant>> = _variants.asStateFlow()

    private val _variantsUnreadable = MutableStateFlow(false)

    /** Verdadeiro quando o arquivo de variantes está corrompido ou é de versão mais nova. */
    val variantsUnreadable: StateFlow<Boolean> = _variantsUnreadable.asStateFlow()

    /** Serializa leituras iniciais e gravações do arquivo de variantes entre corrotinas. */
    private val variantLock = Mutex()

    @Volatile
    private var variantsLoaded = false

    private suspend fun ensureVariantsLoadedLocked() {
        if (variantsLoaded) return
        when (val loaded = withContext(io) { store.loadVariantsResult() }) {
            is VariantLoadResult.Loaded -> {
                _variants.value = loaded.variants
                _variantsUnreadable.value = false
            }
            VariantLoadResult.Unreadable -> {
                _variants.value = emptyList()
                _variantsUnreadable.value = true
            }
        }
        variantsLoaded = true
    }

    fun routineVariant(routineId: String, projectId: String?): RoutineVariant? {
        if (projectId.isNullOrBlank()) return null
        return _variants.value.firstOrNull { it.routine == routineId && it.project == projectId }
    }

    /**
     * Valida e salva uma variante de rotina (tudo ou nada). No modo privado nada vai ao disco.
     */
    suspend fun saveRoutineVariant(
        base: RoutineSpec,
        variant: RoutineVariant,
        isPrivate: Boolean,
        subroutines: Map<String, RoutineSpec> = emptyMap(),
        maxCallsBudget: Int? = null,
    ): RoutineVariantApplication {
        if (isPrivate) {
            return applyRoutineVariant(base, variant, subroutines, maxCallsBudget)
        }
        return variantLock.withLock {
            ensureVariantsLoadedLocked()
            if (_variantsUnreadable.value) {
                return@withLock RoutineVariantApplication.Rejected(listOf(RoutineVariantError.VariantsUnreadable))
            }
            val applied = applyRoutineVariant(base, variant, subroutines, maxCallsBudget)
            if (applied !is RoutineVariantApplication.Applied) return@withLock applied
            val stored = variant.copy(
                version = base.version,
                digest = routineDigest(base),
                lastValid = applied.spec,
            )
            val next = _variants.value.filterNot { it.routine == stored.routine && it.project == stored.project } + stored
            val ok = withContext(io) { store.saveVariants(next) }
            if (ok) {
                _variants.value = next
                return@withLock applied
            }
            val unreadable = withContext(io) { store.loadVariantsResult() } is VariantLoadResult.Unreadable
            if (unreadable) {
                _variantsUnreadable.value = true
                return@withLock RoutineVariantApplication.Rejected(listOf(RoutineVariantError.VariantsUnreadable))
            }
            RoutineVariantApplication.Rejected(listOf(RoutineVariantError.StorageFailed))
        }
    }

    /** Desfaz a variante do projeto. Execuções em curso mantêm seu próprio plano gravado. */
    suspend fun deleteRoutineVariant(routineId: String, projectId: String): Boolean = variantLock.withLock {
        ensureVariantsLoadedLocked()
        if (_variantsUnreadable.value) return@withLock false
        val current = _variants.value
        val next = current.filterNot { it.routine == routineId && it.project == projectId }
        if (next.size == current.size) return@withLock true
        val ok = withContext(io) { store.saveVariants(next) }
        if (ok) {
            _variants.value = next
            return@withLock true
        }
        val unreadable = withContext(io) { store.loadVariantsResult() } is VariantLoadResult.Unreadable
        if (unreadable) {
            _variantsUnreadable.value = true
        }
        false
    }

    fun isPrivate(id: String): Boolean = synchronized(hubLock) { id in privateIds }

    fun newId(): String = ids()

    fun setDraft(draft: SwarmDraft?) {
        _draft.value = draft
        val currentPlanId = draft?.plan?.id
        if (currentPlanId == null || _promptDraft.value?.first != currentPlanId) {
            _promptDraft.value = null
        }
    }

    fun editDraft(change: (SwarmDraft) -> SwarmDraft) = _draft.update { it?.let(change) }

    /** Garante e devolve o rascunho de prompt em memória para o [planId], preservando edições existentes. */
    fun ensurePromptDraft(planId: String, initial: () -> SwarmPromptDraft): SwarmPromptDraft {
        val current = _promptDraft.value
        if (current != null && current.first == planId) return current.second
        val base = initial()
        val draftPrivate = _draft.value?.takeIf { it.plan.id == planId }?.isPrivate == true || isPrivate(planId)
        val restored = if (!draftPrivate && base.isEffectivelyEmpty()) {
            persistedPromptDraft?.copy(contextNotes = base.contextNotes) ?: base
        } else {
            base
        }
        _promptDraft.value = planId to restored
        return restored
    }

    /** Atualiza o rascunho de prompt em memória para o [planId] e persiste localmente quando não-privado. */
    fun editPromptDraft(
        planId: String,
        initial: () -> SwarmPromptDraft,
        change: (SwarmPromptDraft) -> SwarmPromptDraft,
    ) {
        var updated: SwarmPromptDraft? = null
        _promptDraft.update { current ->
            val base = if (current != null && current.first == planId) current.second else initial()
            val next = change(base)
            updated = next
            planId to next
        }
        val draftPrivate = _draft.value?.takeIf { it.plan.id == planId }?.isPrivate == true || isPrivate(planId)
        val toPersist = updated?.withoutContextNotes()
        if (!draftPrivate && toPersist != null && promptDraftStore != null) {
            val hasSecret = !toPersist.isEffectivelyEmpty() &&
                containsSecret(SwarmPromptDraftCodec.encode(toPersist))
            synchronized(promptDraftSlotLock) {
                promptDraftRevision++
                if (hasSecret) {
                    pendingPromptDraft = null
                    hasPendingPromptDraft = false
                    promptDraftDebounceJob?.cancel()
                    promptDraftDebounceJob = null
                } else {
                    persistedPromptDraft = if (toPersist.isEffectivelyEmpty()) null else toPersist
                    pendingPromptDraft = toPersist
                    hasPendingPromptDraft = true
                    promptDraftDebounceJob?.cancel()
                    promptDraftDebounceJob = scope.launch(io) {
                        if (promptDraftDebounceMs > 0L) {
                            delay(promptDraftDebounceMs)
                        }
                        drainPendingPromptDraftLocked()
                    }
                }
            }
        }
    }

    /** Grava imediatamente qualquer rascunho de prompt pendente no disco sem bloquear a thread chamadora. */
    fun flushPromptDraft() {
        if (promptDraftStore == null) return
        val shouldLaunch = synchronized(promptDraftSlotLock) {
            promptDraftDebounceJob?.cancel()
            promptDraftDebounceJob = null
            hasPendingPromptDraft
        }
        if (shouldLaunch) {
            scope.launch(io) {
                drainPendingPromptDraftLocked()
            }
        }
    }

    private suspend fun drainPendingPromptDraftLocked() {
        val draftStore = promptDraftStore ?: return
        promptDraftLock.withLock {
            while (true) {
                val next = synchronized(promptDraftSlotLock) {
                    if (!hasPendingPromptDraft) return@withLock
                    val candidate = pendingPromptDraft
                    pendingPromptDraft = null
                    hasPendingPromptDraft = false
                    candidate
                } ?: return@withLock
                withContext(io) {
                    draftStore.save(next)
                }
            }
        }
    }

    /** Traz as execuções guardadas. As vencidas pelo prazo de [retentionDays] são apagadas. */
    suspend fun restore(retentionDays: Int) {
        val (stored, unreadable) = withContext(io) { store.load() }
        val revisionBeforeLoad = synchronized(promptDraftSlotLock) { promptDraftRevision }
        promptDraftLock.withLock {
            val loadedPromptDraft = promptDraftStore?.let { withContext(io) { it.load() } }
            synchronized(promptDraftSlotLock) {
                if (promptDraftRevision == revisionBeforeLoad) {
                    persistedPromptDraft = loadedPromptDraft
                }
            }
        }
        variantLock.withLock {
            val variantsLoad = withContext(io) { store.loadVariantsResult() }
            withContext(scope.coroutineContext.minusKey(Job)) {
                val toRestore = synchronized(hubLock) {
                    val early = droppedEarly.toSet()
                    droppedEarly.clear()
                    stored.filter { it.id !in entries && it.id !in deleted } to early
                }
                val (runsToOpen, early) = toRestore
                runsToOpen.forEach { run ->
                    val engine = open(run.id)
                    engine.restore(run)
                    engine.dropContext { from(it, early) }
                    // A retenção logo abaixo precisa enxergar a execução antes de o observador rodar.
                    _runs.update { it + (run.id to checkNotNull(engine.state.value)) }
                }
                _unreadable.value = unreadable
                when (variantsLoad) {
                    is VariantLoadResult.Loaded -> {
                        _variants.value = variantsLoad.variants
                        _variantsUnreadable.value = false
                    }
                    VariantLoadResult.Unreadable -> {
                        _variants.value = emptyList()
                        _variantsUnreadable.value = true
                    }
                }
                variantsLoaded = true
                applyRetention(retentionDays)
                _loaded.value = true
            }
        }
    }

    fun expiredCount(retentionDays: Int): Int = expired(retentionDays).size

    fun applyRetention(retentionDays: Int) = expired(retentionDays).forEach(::delete)

    private fun expired(retentionDays: Int): List<String> {
        if (retentionDays <= 0) return emptyList()
        val limit = clock() - retentionDays * DAY_MS
        val privates = synchronized(hubLock) { privateIds.toSet() }
        return _runs.value.values
            .filter { it.updatedAt < limit && it.status != SwarmTaskStatus.Running && it.id !in privates }
            .map { it.id }
    }

    /** Confere e inicia o plano em montagem. Devolve o id da execução ou o motivo de não ter começado. */
    suspend fun start(): Result {
        val draft = _draft.value ?: return Result.Refused(SwarmStart.InvalidPlan)
        val plan = try {
            withContext(Dispatchers.Default) { masked(draft.plan) }
        } catch (failure: Exception) {
            if (failure is kotlin.coroutines.cancellation.CancellationException) throw failure
            return Result.Refused(SwarmStart.MaskFailed)
        }

        var reappliedVariant: Pair<RoutineVariant, RoutineVariant>? = null
        val routine = plan.routine
        if (routine != null && routine.isolatedStepId == null) {
            val variantsSnapshot = _variants.value
            val base = baseRoutineLookup(routine.spec.id) ?: routine.spec
            when (
                val resolved = resolveProjectRoutine(
                    base = base,
                    variants = variantsSnapshot,
                    projectId = routineVariantProjectId(plan),
                    subroutines = routine.subroutines,
                )
            ) {
                is ResolvedProjectRoutine.Conflict -> return Result.Refused(SwarmStart.VariantConflict)
                is ResolvedProjectRoutine.WithVariant -> {
                    if (routine.variantConflict) return Result.Refused(SwarmStart.VariantConflict)
                    if (!planMatchesResolvedVariant(plan, resolved.spec, routine.subroutines)) {
                        return Result.Refused(SwarmStart.VariantOutdated)
                    }
                    if (resolved.reapplied && !draft.isPrivate && !_variantsUnreadable.value) {
                        val previous = variantsSnapshot.firstOrNull {
                            it.routine == resolved.variant.routine && it.project == resolved.variant.project
                        }
                        if (previous != null) {
                            reappliedVariant = previous to resolved.variant
                        }
                    }
                }
                is ResolvedProjectRoutine.Base -> {
                    if (routine.variantConflict) return Result.Refused(SwarmStart.VariantConflict)
                }
            }
        }

        if (validatePlan(plan).isNotEmpty()) return Result.Refused(SwarmStart.InvalidPlan)
        if (draft.needsConsent()) return Result.Refused(SwarmStart.NeedsConsent)
        if (plan.accounts().any { !isUsable(it) }) return Result.Refused(SwarmStart.AccountUnavailable)
        if (sourceGate.check(plan.context.map { it.id }) != SourceCheck.Ok) return Result.Refused(SwarmStart.SourceBlocked)
        // Dois toques no botão: só o primeiro encontra o plano que foi conferido.
        if (!_draft.compareAndSet(draft, null)) return Result.Refused(SwarmStart.InvalidPlan)

        val pending = "novo-${ids()}"
        val engine = engine(pending, draft.isPrivate)
        engine.start(plan)
        val id = checkNotNull(engine.state.value).id
        if (draft.isPrivate) synchronized(hubLock) { privateIds += id }
        register(id, engine)

        reappliedVariant?.let { (previous, updated) ->
            variantLock.withLock {
                val current = _variants.value
                val stillUnchanged = !_variantsUnreadable.value &&
                    current.firstOrNull { it.routine == updated.routine && it.project == updated.project } == previous
                if (stillUnchanged) {
                    val next = current.filterNot { it.routine == updated.routine && it.project == updated.project } + updated
                    val ok = withContext(io) { store.saveVariants(next) }
                    if (ok) _variants.value = next
                }
            }
        }

        return Result.Started(id)
    }

    sealed interface Result {
        data class Started(val id: String) : Result
        data class Refused(val reason: SwarmStart) : Result
    }

    fun pause(id: String) = withEngine(id) { it.pause() }

    fun resume(id: String): Boolean = engineOf(id)?.resume() ?: false

    fun cancel(id: String) = withEngine(id) { it.cancel() }

    fun retry(id: String, taskId: String): Boolean = engineOf(id)?.retry(taskId) ?: false

    fun answer(id: String, text: String): Boolean = engineOf(id)?.answer(text) ?: false

    fun addRound(id: String): Boolean = engineOf(id)?.addRound() ?: false

    fun delete(id: String) {
        val entry = synchronized(hubLock) {
            val removed = entries.remove(id) ?: return
            privateIds -= id
            removed
        }
        deleted += id
        entry.engine.cancel()
        entry.watcher.cancel()
        _runs.update { it - id }
        scope.launch(io) { store.delete(id) }
    }

    /** O acesso a estas fontes acabou: o texto delas sai dos planos guardados e do plano em montagem. */
    fun dropSources(sourceIds: Set<String>) {
        val matches = { id: String -> from(id, sourceIds) }
        scope.launch {
            val snapshotEngines = synchronized(hubLock) {
                if (!_loaded.value) droppedEarly += sourceIds
                entries.values.map { it.engine }
            }
            snapshotEngines.forEach { it.dropContext(matches) }
            editDraft { draft -> draft.copy(plan = draft.plan.copy(context = draft.plan.context.filterNot { matches(it.id) })) }
            val currentDraft = _draft.value
            _promptDraft.update { current ->
                if (current == null || currentDraft == null || current.first != currentDraft.plan.id) {
                    current
                } else {
                    current.first to current.second.copy(
                        contextNotes = currentDraft.plan.context.map { it.name to it.text },
                    )
                }
            }
        }
    }

    private fun from(contextId: String, sourceIds: Set<String>): Boolean = SourceAttachmentId.parse(contextId)?.sourceId in sourceIds

    private fun engineOf(id: String): SwarmEngine? = synchronized(hubLock) { entries[id]?.engine }

    private fun withEngine(id: String, action: (SwarmEngine) -> Unit) {
        engineOf(id)?.let(action)
    }

    private fun masked(plan: SwarmPlan): SwarmPlan = plan.copy(
        goal = redact(plan.goal.trim()),
        criteria = plan.criteria.map { redact(it.trim()) }.filter { it.isNotEmpty() },
        tasks = plan.tasks.map { it.copy(title = redact(it.title.trim()), instructions = redact(it.instructions.trim())) },
        context = plan.context.map { it.copy(name = redact(it.name), text = redact(it.text)) },
        routine = plan.routine?.let { r ->
            r.copy(inputValues = r.inputValues.mapValues { (_, v) -> maskRoutineValue(v) })
        },
    )

    private fun maskRoutineValue(element: kotlinx.serialization.json.JsonElement): kotlinx.serialization.json.JsonElement = when (element) {
        is kotlinx.serialization.json.JsonPrimitive ->
            if (element.isString) kotlinx.serialization.json.JsonPrimitive(redact(element.content)) else element
        is kotlinx.serialization.json.JsonArray ->
            kotlinx.serialization.json.JsonArray(element.map(::maskRoutineValue))
        is kotlinx.serialization.json.JsonObject ->
            kotlinx.serialization.json.JsonObject(element.mapValues { (_, v) -> maskRoutineValue(v) })
    }

    private fun open(id: String): SwarmEngine = engine(id, isPrivate = false).also { register(id, it) }

    private fun register(id: String, engine: SwarmEngine) {
        val watcher = scope.launch {
            engine.state.collect { run -> if (run != null && run.id !in deleted) _runs.update { it + (run.id to run) } }
        }
        synchronized(hubLock) {
            entries[id] = Entry(engine, watcher)
        }
    }

    private fun engine(id: String, isPrivate: Boolean) = SwarmEngine(
        send = send,
        scope = scope,
        ids = ids,
        clock = clock,
        persist = { run ->
            when {
                isPrivate -> true
                run.id in deleted -> false
                else -> withContext(io) { store.save(run).also { if (run.id in deleted) store.delete(run.id) } }
            }
        },
        redact = redact,
        blocked = { spec, material -> blockReason(spec, material) },
        canContinue = { it.belongsTo(project) },
    )

    private suspend fun blockReason(spec: SwarmTaskSpec, material: List<SwarmContext>): String? = when {
        !isUsable(spec.account) -> BLOCK_ACCOUNT
        isRetired(spec.account, spec.modelId) -> BLOCK_MODEL
        material.any { it.text.isEmpty() } -> BLOCK_SOURCE
        else -> when (sourceGate.check(material.map { it.id })) {
            SourceCheck.Ok -> null
            SourceCheck.Unconfirmed -> BLOCK_UNCONFIRMED
            else -> BLOCK_SOURCE
        }
    }

    companion object {
        const val DEFAULT_PROMPT_DRAFT_DEBOUNCE_MS = 750L
        const val BLOCK_ACCOUNT = "account_unavailable"
        const val BLOCK_MODEL = "model_unavailable"
        const val BLOCK_SOURCE = "source_blocked"
        const val BLOCK_UNCONFIRMED = "source_unconfirmed"
        private const val DAY_MS = 24L * 60 * 60 * 1000
    }
}
