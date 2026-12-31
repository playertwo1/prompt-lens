package io.github.playertwo1.promptlens.editor

import io.github.playertwo1.promptlens.core.FidelityReport
import io.github.playertwo1.promptlens.core.OptimizationTarget
import io.github.playertwo1.promptlens.core.ScopeMode
import io.github.playertwo1.promptlens.core.TokenEncoding
import io.github.playertwo1.promptlens.core.appendToDraft
import io.github.playertwo1.promptlens.core.applyScope
import io.github.playertwo1.promptlens.core.checkFidelity
import io.github.playertwo1.promptlens.core.finishOutput
import io.github.playertwo1.promptlens.core.stripScope
import io.github.playertwo1.promptlens.skills.InstructionOrigin
import io.github.playertwo1.promptlens.skills.OriginKind
import io.github.playertwo1.promptlens.skills.SkillSelectionMode
import io.github.playertwo1.promptlens.sources.SourceAttachmentId
import io.github.playertwo1.promptlens.sources.SourceCheck
import io.github.playertwo1.promptlens.sources.SourceGate
import io.github.playertwo1.promptlens.swarm.SwarmSelectionMode
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.time.LocalDateTime
import java.util.UUID
import kotlin.coroutines.cancellation.CancellationException

/** Texto recebido por ACTION_SEND acima deste tamanho é recusado (em bytes UTF-8). */
const val MAX_SHARED_TEXT_BYTES: Int = 1 * 1024 * 1024

/** Resultado de [EditorSession.offerSharedText]. Nenhum caminho chama o motor de melhoria. */
enum class ShareOutcome { Filled, AwaitingChoice, Empty, TooLarge }

/** Escolha do usuário para um texto recebido. */
enum class ReceivedChoice { Replace, Append, Cancel }

enum class AttachOutcome { Added, Duplicate, TotalTooLarge }

/**
 * Única fonte de verdade do rascunho em memória do processo.
 * Todas as mudanças passam por [lock]; a UI só lê [state] e chama as funções públicas.
 * Uma única operação de melhoria por vez; respostas de operação ou revisão antigas são descartadas.
 * O envio é preparado por [PayloadBuilder] fora da thread principal; o motor só recebe o payload.
 */
class EditorSession(
    private val scope: CoroutineScope,
    private val improver: PromptImprover,
    private val newId: () -> String = { UUID.randomUUID().toString() },
    private val payloadDispatcher: CoroutineDispatcher = Dispatchers.Default,
    private val payloadBuilder: PayloadBuilder = PayloadBuilder(),
    private val clock: () -> LocalDateTime = { LocalDateTime.now() },
    private val sourceGate: SourceGate = SourceGate.Open,
    private val tokenEncodingFlow: StateFlow<TokenEncoding> = MutableStateFlow(TokenEncoding.DEFAULT),
    private val onTokenEncodingChange: (TokenEncoding) -> Unit = { encoding ->
        (tokenEncodingFlow as? MutableStateFlow)?.value = encoding
    },
    private val customTokenBudgetFlow: StateFlow<Int?> = MutableStateFlow(null),
    private val onCustomTokenBudgetChange: (Int?) -> Unit = { budget ->
        (customTokenBudgetFlow as? MutableStateFlow)?.value = budget
    },
    private val initialTarget: OptimizationTarget = OptimizationTarget.USER_PROMPT,
    private val onTargetChange: (OptimizationTarget) -> Unit = {},
) {
    private val lock = Any()
    private var job: Job? = null
    private var fidelityJob: Job? = null
    private var freshReaderJob: Job? = null
    private var freshReaderRequestId: Long = 0L

    /** Origens que a pessoa viu na última prévia. O envio recusa uma vez se elas mudaram depois. */
    private var previewedOrigins: List<InstructionOrigin>? = null

    /** Rascunho que a melhoria em curso está usando. */
    private var runningDraft: Draft? = null

    private val _state = MutableStateFlow(
        EditorUiState(
            draft = Draft(
                id = newId(),
                revision = 0L,
                text = "",
                mode = EditorMode.Auto,
                projectId = null,
                level = DEFAULT_CONTEXT_LEVEL,
                attachments = emptyList(),
                target = initialTarget,
            ),
        ),
    )
    val state: StateFlow<EditorUiState> = _state.asStateFlow()

    /** Texto bruto já recebido da melhoria em curso; vazio fora dela. Separado de [state] para não redesenhar o editor. */
    private val _partial = MutableStateFlow("")
    val partial: StateFlow<String> = _partial.asStateFlow()

    val tokenEncoding: StateFlow<TokenEncoding> get() = tokenEncodingFlow

    fun setTokenEncoding(encoding: TokenEncoding) = onTokenEncodingChange(encoding)

    val customTokenBudget: StateFlow<Int?> get() = customTokenBudgetFlow

    /** Define um teto personalizado de tokens; valores `<= 0` ou `null` voltam ao padrão do nível. */
    fun setCustomTokenBudget(budget: Int?) = onCustomTokenBudgetChange(budget?.takeIf { it > 0 })

    val source: ResultSource get() = improver.source

    /** Origem reativa para a UI atualizar automaticamente quando contas, pausas ou escolhas mudam. */
    val sourceFlow: StateFlow<ResultSource> by lazy {
        improver.sourceFlow.stateIn(
            scope = scope,
            started = SharingStarted.WhileSubscribed(),
            initialValue = improver.source,
        )
    }

    fun updateText(text: String) = changeDraft { d -> if (d.text == text) null else d.copy(text = text) }

    fun setMode(mode: EditorMode) = changeDraft { d -> if (d.mode == mode) null else d.copy(mode = mode) }

    fun setOptimizationTarget(target: OptimizationTarget) {
        onTargetChange(target)
        changeDraft { d -> if (d.target == target) null else d.copy(target = target) }
    }

    fun setLevel(level: Int) {
        val clamped = level.coerceIn(MIN_CONTEXT_LEVEL, MAX_CONTEXT_LEVEL)
        changeDraft { d -> if (d.level == clamped) null else d.copy(level = clamped) }
    }

    /** Estrutura embutida do core, ou null para nenhuma. */
    fun setStructure(structureId: String?) = changeDraft { d -> if (d.structureId == structureId) null else d.copy(structureId = structureId) }

    /** Define o modo dinâmico de Skills para o envio do Melhorar. */
    fun setSkillSelection(selection: SkillSelectionMode) = changeDraft { d ->
        if (d.skillSelection == selection) null else d.copy(skillSelection = selection)
    }

    /** Define o modo dinâmico de Enxame para o envio do Melhorar, independente das Skills. */
    fun setSwarmSelection(selection: SwarmSelectionMode) = changeDraft { d ->
        if (d.swarmSelection == selection) null else d.copy(swarmSelection = selection)
    }

    /** Soma o anexo ao rascunho se couber no teto total. Não cria revisão para duplicatas. */
    fun addAttachment(attachment: Attachment): AttachOutcome {
        synchronized(lock) {
            val current = _state.value.draft.attachments
            if (current.any { it.id == attachment.id }) return AttachOutcome.Duplicate
            val total = current.sumOf { it.bytes } + attachment.bytes
            if (total > MAX_TOTAL_ATTACHMENT_BYTES) return AttachOutcome.TotalTooLarge
            changeDraft { d -> d.copy(attachments = d.attachments + attachment) }
            return AttachOutcome.Added
        }
    }

    fun removeAttachment(id: String) = changeDraft { d ->
        if (d.attachments.none { it.id == id }) {
            null
        } else {
            d.copy(attachments = d.attachments.filterNot { it.id == id })
        }
    }

    /** Retira do rascunho os trechos das fontes informadas e interrompe uma melhoria que os esteja usando. */
    fun dropSources(sourceIds: Set<String>) {
        val uses: (Draft) -> Boolean = { d ->
            d.attachments.any { SourceAttachmentId.parse(it.id)?.sourceId in sourceIds }
        }
        synchronized(lock) {
            val s = _state.value
            if (s.operation is ImproveState.Running && runningDraft?.let(uses) == true) {
                job?.cancel()
                job = null
                _partial.value = ""
                _state.value = s.copy(operation = ImproveState.Failed(FailureReason.SourceBlocked))
            }
            val failed = _state.value.operation as? ImproveState.Failed
            changeDraft { d ->
                if (uses(d)) d.copy(attachments = d.attachments.filterNot { SourceAttachmentId.parse(it.id)?.sourceId in sourceIds }) else null
            }
            // A mudança do rascunho apagaria o motivo, e a pessoa precisa saber por que nada foi enviado.
            if (failed?.reason == FailureReason.SourceBlocked) _state.value = _state.value.copy(operation = failed)
        }
    }

    /** Acrescenta um trecho (por exemplo, um prompt rápido) ao rascunho. Não melhora nada. */
    fun insertText(text: String) {
        if (text.isBlank()) return
        changeDraft { d -> d.copy(text = appendToDraft(d.text, text)) }
    }

    /**
     * Recebe um texto compartilhado. Com rascunho vazio, preenche o rascunho; caso contrário guarda o
     * texto para o usuário escolher. Nunca inicia a melhoria.
     */
    fun offerSharedText(text: String): ShareOutcome {
        if (text.isBlank()) return ShareOutcome.Empty
        if (text.toByteArray(Charsets.UTF_8).size > MAX_SHARED_TEXT_BYTES) return ShareOutcome.TooLarge
        synchronized(lock) {
            val s = _state.value
            if (s.draft.text.isBlank()) {
                changeDraft { d -> d.copy(text = text) }
                return ShareOutcome.Filled
            }
            _state.value = s.copy(received = ReceivedText(text))
            return ShareOutcome.AwaitingChoice
        }
    }

    /** Resolve o texto recebido pendente. [ReceivedChoice.Cancel] descarta o texto sem tocar no rascunho. */
    fun resolveReceived(choice: ReceivedChoice) {
        synchronized(lock) {
            val s = _state.value
            val received = s.received ?: return
            _state.value = s.copy(received = null)
            when (choice) {
                ReceivedChoice.Replace -> changeDraft { d -> if (d.text == received.text) null else d.copy(text = received.text) }
                ReceivedChoice.Append -> changeDraft { d -> d.copy(text = appendToDraft(d.text, received.text)) }
                ReceivedChoice.Cancel -> Unit
            }
        }
    }

    /** Monta a prévia usando o mesmo [PayloadBuilder] do envio (sem segunda montagem). */
    fun buildPreview(draft: Draft = _state.value.draft): PayloadResult {
        val result = payloadBuilder.build(draft)
        synchronized(lock) { previewedOrigins = (result as? PayloadResult.Ready)?.payload?.origins }
        return result
    }

    /**
     * Inicia a melhoria. Ignorado se já houver uma em andamento, se o texto estiver vazio ou se houver
     * variável que não pode ser resolvida. O envio é preparado fora da thread principal.
     * Se projeto ou regra mudou depois da última prévia, recusa com [FailureReason.OriginsChanged] (zero
     * chamadas). O aviso vale uma vez: tocar de novo envia com as origens atuais.
     */
    fun improve() {
        synchronized(lock) {
            val s = _state.value
            if (s.operation is ImproveState.Running) return
            if (s.draft.text.isBlank()) return
            if (unresolvedVariables(s.draft.text, clock()).isNotEmpty()) return
            fidelityJob?.cancel()
            fidelityJob = null
            val operationId = newId()
            val snapshot = s.draft
            freshReaderRequestId += 1L
            freshReaderJob?.cancel()
            freshReaderJob = null
            _state.value = s.copy(
                operation = ImproveState.Running(operationId),
                resultEdit = null,
                resultPresented = false,
                notice = null,
                freshReader = FreshReaderState(),
            )
            runningDraft = snapshot
            job = scope.launch { execute(operationId, snapshot, previewedOrigins) }
        }
    }

    /**
     * Envia um turno de refinamento sobre o resultado atual (ou sua edição manual) sem alterar o
     * rascunho original. Passa pelo mesmo [SourceGate], redação e checagem de revisão.
     */
    fun refine(instruction: String) {
        synchronized(lock) {
            val s = _state.value
            val done = s.operation as? ImproveState.Done ?: return
            val trimmed = instruction.trim()
            if (trimmed.isEmpty()) return
            if (s.draft.text.isBlank()) return
            if (unresolvedVariables(s.draft.text, clock()).isNotEmpty()) return
            fidelityJob?.cancel()
            fidelityJob = null
            freshReaderRequestId += 1L
            freshReaderJob?.cancel()
            freshReaderJob = null
            val operationId = newId()
            val snapshot = s.draft
            val priorResult = s.resultEdit ?: done.result.text
            _state.value = s.copy(
                operation = ImproveState.Running(operationId, previousResult = done.result),
                resultEdit = null,
                notice = null,
                freshReader = FreshReaderState(),
            )
            runningDraft = snapshot
            job = scope.launch {
                execute(
                    operationId = operationId,
                    snapshot = snapshot,
                    previewed = previewedOrigins,
                    priorResult = priorResult,
                    refinement = trimmed,
                    priorSensitive = done.result.sensitive,
                )
            }
        }
    }

    /** Interrompe a operação atual. O texto do rascunho não muda. */
    fun cancel() {
        synchronized(lock) {
            val s = _state.value
            val running = s.operation as? ImproveState.Running ?: return
            job?.cancel()
            job = null
            _partial.value = ""
            _state.value = s.copy(
                operation = running.previousResult?.let { ImproveState.Done(it) } ?: ImproveState.Idle,
            )
        }
    }

    /** Edita a cópia do resultado e reavalia a fidelidade localmente com debounce. */
    fun editResult(text: String) {
        synchronized(lock) {
            val s = _state.value
            val done = s.operation as? ImproveState.Done ?: return
            if (s.freshReader.forText != text) {
                freshReaderRequestId += 1L
                freshReaderJob?.cancel()
                freshReaderJob = null
            }
            _state.value = s.copy(
                resultEdit = text,
                freshReader = if (s.freshReader.forText == text) s.freshReader else FreshReaderState(),
            )
            val inputs = done.result.fidelityInputs ?: return
            val targetDraftId = done.result.draftId
            val targetRevision = done.result.revision
            fidelityJob?.cancel()
            fidelityJob = scope.launch {
                delay(FIDELITY_RECHECK_DEBOUNCE_MS)
                val report = fidelityOf(payloadDispatcher, inputs, text)
                synchronized(lock) {
                    val latest = _state.value
                    val latestDone = latest.operation as? ImproveState.Done ?: return@synchronized
                    if (latestDone.result.draftId != targetDraftId || latestDone.result.revision != targetRevision) {
                        return@synchronized
                    }
                    if ((latest.resultEdit ?: latestDone.result.text) != text) return@synchronized
                    _state.value = latest.copy(
                        operation = ImproveState.Done(latestDone.result.copy(fidelity = report)),
                    )
                }
            }
        }
    }

    /** Fecha o resultado sem aplicá-lo. O rascunho original continua igual. */
    fun dismissResult() {
        synchronized(lock) {
            val s = _state.value
            if (s.operation !is ImproveState.Done) return
            fidelityJob?.cancel()
            fidelityJob = null
            freshReaderRequestId += 1L
            freshReaderJob?.cancel()
            freshReaderJob = null
            _state.value = s.copy(
                operation = ImproveState.Idle,
                resultEdit = null,
                resultPresented = false,
                freshReader = FreshReaderState(),
            )
        }
    }

    /** Fecha o estado de falha sem alterar o texto nem a revisão do rascunho. */
    fun dismissFailure() {
        synchronized(lock) {
            val s = _state.value
            if (s.operation !is ImproveState.Failed) return
            _state.value = s.copy(operation = ImproveState.Idle)
        }
    }

    /** Aplica o resultado (ou a edição dele) ao rascunho e guarda o texto anterior para desfazer. */
    fun acceptResult() {
        synchronized(lock) {
            val s = _state.value
            val done = s.operation as? ImproveState.Done ?: return
            fidelityJob?.cancel()
            fidelityJob = null
            val accepted = s.resultEdit ?: done.result.text
            val previous = s.draft.text
            freshReaderRequestId += 1L
            freshReaderJob?.cancel()
            freshReaderJob = null
            _state.value = s.copy(
                draft = s.draft.copy(text = accepted, revision = s.draft.revision + 1),
                operation = ImproveState.Idle,
                resultEdit = null,
                resultPresented = false,
                undo = UndoPoint(previousText = previous, acceptedText = accepted),
                notice = null,
                freshReader = FreshReaderState(),
            )
        }
    }

    /**
     * Executa manualmente o teste opcional do leitor novo (R13).
     * Envia apenas o prompt final melhorado, nunca o pedido original nem o histórico.
     */
    fun runFreshReader() {
        synchronized(lock) {
            val s = _state.value
            val done = s.operation as? ImproveState.Done ?: return
            if (s.freshReader.busy) return
            val candidate = s.resultEdit ?: done.result.text
            if (candidate.isBlank()) return
            freshReaderJob?.cancel()
            val requestId = freshReaderRequestId + 1L
            freshReaderRequestId = requestId
            _state.value = s.copy(
                freshReader = FreshReaderState(busy = true, forText = candidate),
            )
            freshReaderJob = scope.launch {
                val outcome = try {
                    Result.success(improver.runFreshReader(candidate))
                } catch (cancelled: CancellationException) {
                    throw cancelled
                } catch (error: Exception) {
                    Result.failure(error)
                }
                synchronized(lock) {
                    if (freshReaderRequestId != requestId) return@synchronized
                    val latest = _state.value
                    val latestDone = latest.operation as? ImproveState.Done ?: return@synchronized
                    val currentText = latest.resultEdit ?: latestDone.result.text
                    if (currentText != candidate || !latest.freshReader.busy) return@synchronized
                    freshReaderJob = null
                    _state.value = latest.copy(
                        freshReader = outcome.fold(
                            onSuccess = { raw ->
                                val trimmed = raw.trim()
                                if (trimmed.isEmpty()) {
                                    FreshReaderState(
                                        busy = false,
                                        error = FreshReaderError.EmptyResponse,
                                        forText = candidate,
                                    )
                                } else {
                                    FreshReaderState(busy = false, output = trimmed, forText = candidate)
                                }
                            },
                            onFailure = { failure ->
                                val typedError = when (failure) {
                                    is NoProviderException -> FreshReaderError.Failed(FailureReason.NoProvider)
                                    is ImproveFailedException -> FreshReaderError.Failed(failure.reason)
                                    else -> FreshReaderError.Unexpected
                                }
                                FreshReaderState(
                                    busy = false,
                                    error = typedError,
                                    forText = candidate,
                                )
                            },
                        ),
                    )
                }
            }
        }
    }

    /** Cancela a consulta em andamento do leitor novo e limpa o cartão sem alterar o prompt. */
    fun cancelFreshReader() {
        synchronized(lock) {
            val s = _state.value
            freshReaderRequestId += 1L
            freshReaderJob?.cancel()
            freshReaderJob = null
            if (s.freshReader != FreshReaderState()) {
                _state.value = s.copy(freshReader = FreshReaderState())
            }
        }
    }

    /** Dispensa o cartão do leitor novo sem alterar o prompt melhorado. */
    fun dismissFreshReader() {
        synchronized(lock) {
            val s = _state.value
            freshReaderRequestId += 1L
            freshReaderJob?.cancel()
            freshReaderJob = null
            if (s.freshReader != FreshReaderState()) {
                _state.value = s.copy(freshReader = FreshReaderState())
            }
        }
    }

    /** Troca o rascunho por um texto pronto (proposta de uma skill) e guarda o anterior para desfazer. */
    fun replaceText(text: String) {
        synchronized(lock) {
            val s = _state.value
            if (text.isBlank() || text == s.draft.text) return
            _state.value = invalidate(s).copy(
                draft = s.draft.copy(text = text, revision = s.draft.revision + 1),
                undo = UndoPoint(previousText = s.draft.text, acceptedText = text),
                notice = null,
            )
        }
    }

    /** Restaura o texto anterior à última aceitação, desde que o rascunho ainda seja o texto aceito. */
    fun undo() {
        synchronized(lock) {
            val s = _state.value
            val point = s.undo ?: return
            if (s.draft.text != point.acceptedText) {
                _state.value = s.copy(undo = null)
                return
            }
            _state.value = invalidate(s).copy(
                draft = s.draft.copy(text = point.previousText, revision = s.draft.revision + 1),
                undo = null,
            )
        }
    }

    /** Marca que o resultado já foi mostrado em tela cheia, para não abrir duas vezes. */
    fun markResultPresented() {
        synchronized(lock) {
            val s = _state.value
            if (s.operation is ImproveState.Done && !s.resultPresented) {
                _state.value = s.copy(resultPresented = true)
            }
        }
    }

    /** Aviso pontual para a UI (ex.: anexos perdidos na restauração). Qualquer mudança do rascunho o limpa. */
    fun announce(notice: EditorNotice) {
        synchronized(lock) {
            _state.value = _state.value.copy(notice = notice)
        }
    }

    fun clearNotice() {
        synchronized(lock) {
            val s = _state.value
            if (s.notice != null) _state.value = s.copy(notice = null)
        }
    }

    /** Texto e escolhas para o SavedState da Activity. */
    fun snapshot(): DraftSnapshot {
        val d = _state.value.draft
        return DraftSnapshot(d.text, d.mode, d.level, d.projectId, d.attachments, d.structureId, d.target)
    }

    /** Restaura só em sessão nova (sem edições), por exemplo após morte do processo. Não repete melhorias. */
    fun restore(snapshot: DraftSnapshot) {
        synchronized(lock) {
            val s = _state.value
            if (s.draft.revision != 0L || s.draft.text.isNotEmpty()) return
            _state.value = s.copy(
                draft = s.draft.copy(
                    text = snapshot.text,
                    mode = snapshot.mode,
                    level = snapshot.level.coerceIn(MIN_CONTEXT_LEVEL, MAX_CONTEXT_LEVEL),
                    projectId = snapshot.projectId,
                    attachments = snapshot.attachments,
                    structureId = snapshot.structureId,
                    target = snapshot.target,
                    revision = 1L,
                ),
            )
        }
    }

    /** Modo e estrutura são escolhas do próprio rascunho; só o que vem de fora dele pede nova revisão. */
    private fun external(origins: List<InstructionOrigin>) = origins.filter { it.kind != OriginKind.InstrucaoInterna }

    private suspend fun execute(
        operationId: String,
        snapshot: Draft,
        previewed: List<InstructionOrigin>?,
        priorResult: String? = null,
        refinement: String? = null,
        priorSensitive: Boolean = false,
    ) {
        val outcome = try {
            val prepared = when (sourceGate.check(snapshot.attachments.map { it.id })) {
                SourceCheck.Ok -> withContext(payloadDispatcher) {
                    payloadBuilder.build(snapshot, priorResult = priorResult, refinement = refinement)
                }
                SourceCheck.Blocked -> PayloadResult.Blocked(FailureReason.SourceBlocked)
                SourceCheck.Unconfirmed -> PayloadResult.Blocked(FailureReason.SourceUnconfirmed)
            }
            when (prepared) {
                is PayloadResult.Blocked -> Outcome.Failure(prepared.reason)
                is PayloadResult.Ready -> runPrepared(operationId, prepared.payload, previewed, priorSensitive)
            }
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (missing: NoProviderException) {
            Outcome.Failure(FailureReason.NoProvider)
        } catch (failed: ImproveFailedException) {
            Outcome.Failure(failed.reason)
        } catch (error: Exception) {
            Outcome.Failure(FailureReason.Unexpected)
        }
        complete(operationId, snapshot, outcome)
    }

    /** Uma operação cancelada que ainda recebe texto não escreve na seguinte. */
    private fun showPartial(operationId: String, text: String) {
        synchronized(lock) {
            if ((_state.value.operation as? ImproveState.Running)?.operationId == operationId) _partial.value = text
        }
    }

    private suspend fun runPrepared(
        operationId: String,
        payload: PreparedPayload,
        previewed: List<InstructionOrigin>?,
        priorSensitive: Boolean,
    ): Outcome {
        if (previewed != null && external(payload.origins) != external(previewed)) {
            synchronized(lock) { previewedOrigins = null }
            return Outcome.Failure(FailureReason.OriginsChanged)
        }
        // Sem chamada ao motor quando o core devolve o próprio texto (comando sozinho).
        val bypass = payload.bypass
        val (text, origin) = if (bypass != null) {
            bypass to improver.source
        } else {
            val improved = improver.improve(payload) { showPartial(operationId, it) }
            finishOutput(improved.text, payload.activeCommand) to improved.source
        }
        if (text.isNullOrBlank()) return Outcome.Failure(FailureReason.Unexpected)
        // O que o motor não escreveu (comando sozinho) não é conferido.
        val fidelityInputs = if (bypass != null) null else fidelityInputsOf(payload)
        val fidelity = fidelityInputs?.let { fidelityOf(payloadDispatcher, it, text) }
        return Outcome.Success(
            text = text,
            source = origin,
            sensitive = payload.maskedSecrets > 0 || priorSensitive,
            fidelity = fidelity,
            fidelityInputs = fidelityInputs,
        )
    }

    private fun complete(operationId: String, snapshot: Draft, outcome: Outcome) {
        synchronized(lock) {
            val s = _state.value
            val running = s.operation as? ImproveState.Running ?: return
            if (running.operationId != operationId) return
            job = null
            _partial.value = ""
            // A fonte bloqueada tirou os próprios trechos do rascunho; a pessoa precisa saber por que nada foi enviado.
            val sourceBlocked = (outcome as? Outcome.Failure)?.reason == FailureReason.SourceBlocked
            if (s.draft.revision != snapshot.revision && !sourceBlocked) {
                _state.value = s.copy(operation = ImproveState.Idle, notice = EditorNotice.StaleResultDiscarded)
                return
            }
            _state.value = s.copy(
                operation = when (outcome) {
                    is Outcome.Success -> ImproveState.Done(
                        ImproveResult(
                            draftId = snapshot.id,
                            revision = snapshot.revision,
                            text = outcome.text,
                            source = outcome.source,
                            sensitive = outcome.sensitive,
                            fidelity = outcome.fidelity,
                            fidelityInputs = outcome.fidelityInputs,
                        ),
                    )
                    is Outcome.Failure -> ImproveState.Failed(outcome.reason)
                },
            )
        }
    }

    /** Aplica uma mudança de rascunho: incrementa a revisão e descarta resultado e desfazer incompatíveis. */
    private inline fun changeDraft(transform: (Draft) -> Draft?) {
        synchronized(lock) {
            val s = _state.value
            val next = transform(s.draft) ?: return
            val bumped = next.copy(revision = s.draft.revision + 1)
            val base = invalidate(s)
            _state.value = base.copy(
                draft = bumped,
                undo = s.undo?.takeIf { bumped.text == it.acceptedText },
            )
        }
    }

    /** Resultado e aviso dependem do rascunho; qualquer mudança os descarta. Operação em curso continua. */
    private fun invalidate(s: EditorUiState): EditorUiState {
        fidelityJob?.cancel()
        fidelityJob = null
        val keepRunning = s.operation is ImproveState.Running
        if (!keepRunning) {
            freshReaderRequestId += 1L
            freshReaderJob?.cancel()
            freshReaderJob = null
        }
        return s.copy(
            operation = if (keepRunning) s.operation else ImproveState.Idle,
            resultEdit = null,
            resultPresented = false,
            notice = null,
            freshReader = if (keepRunning) s.freshReader else FreshReaderState(),
        )
    }

    private sealed interface Outcome {
        data class Success(
            val text: String,
            val source: ResultSource,
            val sensitive: Boolean,
            val fidelity: FidelityReport?,
            val fidelityInputs: FidelityInputs?,
        ) : Outcome
        data class Failure(val reason: FailureReason) : Outcome
    }

    private companion object {
        const val FIDELITY_RECHECK_DEBOUNCE_MS = 250L
    }
}

private fun fidelityInputsOf(payload: PreparedPayload): FidelityInputs {
    val context = (listOf(payload.activeCommand.orEmpty(), payload.user) + payload.systemContext)
        .joinToString("\n")
    return FidelityInputs(request = payload.request, context = context)
}

/** Uma falha da conferência nunca derruba um resultado pronto. Nada dela vai para log. */
private suspend fun fidelityOf(
    dispatcher: CoroutineDispatcher,
    inputs: FidelityInputs,
    improved: String,
): FidelityReport? = withContext(dispatcher) {
    runCatching {
        checkFidelity(inputs.request, inputs.context, improved)
    }.getOrNull()
}

/**
 * Aplica [mode] de escopo ao rascunho atual sem chamar o motor de melhoria (ou restaura o
 * original exato quando [mode] é null), reutilizando o caminho de [EditorSession.replaceText] com desfazer.
 */
fun EditorSession.applyScope(mode: ScopeMode?, defaultLang: String = "pt") {
    val current = state.value.draft.text
    if (current.isBlank()) return
    val updated = if (mode == null) stripScope(current) else applyScope(current, mode, defaultLang)
    replaceText(updated)
}
