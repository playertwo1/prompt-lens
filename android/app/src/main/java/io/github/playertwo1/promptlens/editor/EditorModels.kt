package io.github.playertwo1.promptlens.editor

import io.github.playertwo1.promptlens.core.FidelityReport
import io.github.playertwo1.promptlens.core.OptimizationTarget
import io.github.playertwo1.promptlens.skills.SkillSelectionMode
import io.github.playertwo1.promptlens.swarm.SwarmSelectionMode
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.flowOf

/** Modos de melhoria. Os rótulos ficam em res/values, nunca no código. */
enum class EditorMode { Auto, BugFix, FeatureSpec, Refactor }

enum class AttachmentKind { File, Snippet }

/**
 * Anexo do rascunho. [text] é o conteúdo já lido e validado por [AttachmentReader]; não é gravado em
 * disco. [bytes] é o tamanho UTF-8 usado no teto total de [MAX_TOTAL_ATTACHMENT_BYTES].
 */
data class Attachment(
    val id: String,
    val name: String,
    val kind: AttachmentKind,
    val text: String,
) {
    val bytes: Long = text.toByteArray(Charsets.UTF_8).size.toLong()

    /** Nunca expõe nome nem conteúdo do anexo em log ou snapshot. */
    override fun toString(): String = "Attachment(id=$id, kind=$kind, bytes=$bytes)"
}

/**
 * Rascunho em edição. [revision] cresce a cada mudança real de conteúdo, modo, nível, estrutura ou
 * anexos. Respostas de uma revisão anterior nunca são aplicadas. [level] é o número da UI (1..5).
 */
data class Draft(
    val id: String,
    val revision: Long,
    val text: String,
    val mode: EditorMode,
    val projectId: String?,
    val level: Int,
    val attachments: List<Attachment>,
    /** Id de uma estrutura embutida do core (`brief`, `steps`, `spec`, `plan`), ou null. */
    val structureId: String? = null,
    /** Estratégia dinâmica de Skills aplicada ao envio (começa desligada). */
    val skillSelection: SkillSelectionMode = SkillSelectionMode.Off,
    /** Estratégia dinâmica de Enxame aplicada ao envio, sozinha ou junto com Skills (começa desligada). */
    val swarmSelection: SwarmSelectionMode = SwarmSelectionMode.Off,
    /** Alvo da otimização: prompt de usuário (padrão) ou system prompt reutilizável. */
    val target: OptimizationTarget = OptimizationTarget.USER_PROMPT,
)

/** Origem do texto melhorado. [Synthetic] é a saída simulada de debug e deve ser rotulada na UI. */
sealed interface ResultSource {
    data object Synthetic : ResultSource
    data class Provider(val name: String) : ResultSource
}

/** Entradas mascaradas usadas na conferência local de fidelidade. Só em memória; nunca gravadas. */
data class FidelityInputs(val request: String, val context: String) {
    override fun toString(): String = "FidelityInputs(redacted)"
}

data class ImproveResult(
    val draftId: String,
    val revision: Long,
    val text: String,
    val source: ResultSource,
    /** Houve segredo mascarado no envio: a cópia do resultado é marcada como sensível. */
    val sensitive: Boolean = false,
    /** Conferência automática contra o pedido e o contexto enviados. Só em memória; nunca é gravada. */
    val fidelity: FidelityReport? = null,
    /** Pedido e contexto mascarados mantidos só em memória para reavaliar fidelidade ao editar. */
    val fidelityInputs: FidelityInputs? = null,
)

/** Motivo de falha exibido ao usuário. [RedactionFailed] bloqueia o envio (falha fechada). */
enum class FailureReason {
    NoProvider,
    Unexpected,
    RedactionFailed,
    ReauthRequired,
    UsageLimit,
    Offline,
    Forbidden,
    ServiceUnavailable,
    ModelRemoved,
    Refused,
    OutputLimit,
    RequestTooLarge,

    /** A conta escolhida está pausada ou desconectada: pede nova escolha, sem trocar em silêncio. */
    ChosenUnavailable,

    /** Uma fonte do rascunho perdeu o acesso: nada foi enviado e os trechos dela saíram. */
    SourceBlocked,

    /** A origem de uma fonte não confirmou o acesso agora. Nada foi enviado. */
    SourceUnconfirmed,

    /** Projeto, regra ou instrução mudou depois da prévia. Nada foi enviado até revisar. */
    OriginsChanged,

    /** Uma skill selecionada no Melhorar não foi encontrada ou ficou indisponível. */
    SkillUnavailable,

    /** O modo Combinado do Enxame está sem nenhum modelo escolhido. */
    SwarmUnavailable,
}

sealed interface ImproveState {
    data object Idle : ImproveState
    data class Running(val operationId: String, val previousResult: ImproveResult? = null) : ImproveState
    data class Done(val result: ImproveResult) : ImproveState
    data class Failed(val reason: FailureReason) : ImproveState
}

/** Avisos pontuais para a UI, por exemplo resposta antiga descartada. */
enum class EditorNotice {
    StaleResultDiscarded,

    /** O processo foi morto com anexos no rascunho: o conteúdo não é salvo e precisa ser adicionado de novo. */
    AttachmentsLost,
}

/** Texto anterior a uma aceitação, válido enquanto o rascunho ainda é o texto aceito. */
data class UndoPoint(val previousText: String, val acceptedText: String)

/**
 * Texto recebido por ACTION_SEND que espera escolha do usuário (rascunho já preenchido).
 * Nunca dispara melhoria por si só.
 */
data class ReceivedText(val text: String)

/** Erro tipado do leitor novo (R13), sempre traduzido via recursos de string na UI. */
sealed interface FreshReaderError {
    data class Failed(val reason: FailureReason) : FreshReaderError
    data object EmptyResponse : FreshReaderError
    data object Unexpected : FreshReaderError
}

/** Estado em memória do cartão opcional "Leitor novo" (R13). Nunca é persistido. */
data class FreshReaderState(
    val busy: Boolean = false,
    val output: String? = null,
    val error: FreshReaderError? = null,
    val forText: String = "",
)

data class EditorUiState(
    val draft: Draft,
    val operation: ImproveState = ImproveState.Idle,
    val resultEdit: String? = null,
    val undo: UndoPoint? = null,
    val resultPresented: Boolean = false,
    val notice: EditorNotice? = null,
    val received: ReceivedText? = null,
    val freshReader: FreshReaderState = FreshReaderState(),
)

/** Estado que sobrevive à recriação da Activity via SavedState (sem persistência em disco). */
data class DraftSnapshot(
    val text: String,
    val mode: EditorMode,
    val level: Int,
    val projectId: String?,
    val attachments: List<Attachment>,
    val structureId: String? = null,
    val target: OptimizationTarget = OptimizationTarget.USER_PROMPT,
)

/**
 * Motor de melhoria. Recebe só o [PreparedPayload] (já mascarado e limitado); nunca o rascunho bruto.
 * Implementações reais chegam com as contas; debug usa saída simulada.
 */
interface PromptImprover {
    /** Origem que um envio feito agora usaria (escolha resolvida agora). Para rótulo antes de enviar. */
    val source: ResultSource

    /** Fluxo reativo da origem resolvida para que a UI atualize quando contas ou escolhas mudam. */
    val sourceFlow: Flow<ResultSource>
        get() = flowOf(source)

    /** Texto bruto do modelo e a origem da conta que de fato respondeu. Pode lançar [NoProviderException]. */
    suspend fun improve(payload: PreparedPayload): ImprovedText

    /** Como [improve], avisando todo o texto bruto recebido até agora. Quem não transmite só entrega o final. */
    suspend fun improve(payload: PreparedPayload, onPartial: (String) -> Unit): ImprovedText = improve(payload)

    /**
     * Executa o teste opcional do leitor novo (R13) enviando apenas [candidate],
     * sem o pedido original, contexto ou histórico.
     */
    suspend fun runFreshReader(candidate: String): String = throw NoProviderException()
}

/** Resultado de um envio: o texto e a origem fixada no momento do envio, nunca a escolha de depois. */
data class ImprovedText(val text: String, val source: ResultSource)

class NoProviderException : IllegalStateException("Nenhum provedor conectado")

/** Falha de um provedor já traduzida para o motivo mostrado no editor. Nunca carrega o texto do envio. */
class ImproveFailedException(val reason: FailureReason) : RuntimeException("Melhoria falhou: ${reason.name}")
