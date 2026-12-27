package io.github.playertwo1.promptlens.agent.autonomy

import io.github.playertwo1.promptlens.agent.AccountRef
import java.security.MessageDigest

/**
 * Modo de autonomia da sessão (A4a, decisão D7). Só uma ação do usuário na interface troca o modo: nada
 * vindo de resposta da IA, de arquivo ou de adaptador tem caminho para esta escolha.
 */
enum class AutonomyMode(val storageKey: String) {
    Supervised("supervised"),
    Moderate("moderate"),
    Advanced("advanced"),
    ;

    companion object {
        /** Valor ausente ou corrompido vira Supervisionado, o mais restrito. */
        fun fromStored(value: String?): AutonomyMode = entries.firstOrNull { it.storageKey == value } ?: Supervised
    }
}

/** Uma linha da matriz D7 por tipo de ação. [Unknown] nunca é permitida. */
enum class ActionKind {
    ReadProject,
    EditReversible,
    RunIsolatedTest,
    Commit,
    CreateBranch,
    Push,
    OpenPullRequest,
    DeleteData,
    ExpandScope,
    Merge,
    DeleteBranch,
    ExternalWorkflow,
    CreateTag,
    PublishRelease,
    Unknown,
}

enum class BlockReason {
    /** A operação não existe nesta versão. Bloqueada em todos os modos. */
    Unavailable,
    UnknownAction,
    OutOfScope,

    /** Faltam sessão, conta, projeto, destino, argumentos ou revisão. */
    IdentityIncomplete,

    /** Sessão ou conta da ação não são as da barreira, ou a ação mudou desde a apresentada. */
    IdentityMismatch,

    /** A ação exige confirmação, mas não há título, alvo, detalhe e consequência não vazios. Nunca se pede aprovação às cegas. */
    PresentationIncomplete,

    /** Conta pausada no app. Nenhum efeito dela roda enquanto estiver pausada. */
    AccountPaused,

    /** Conta desconectada. Os pedidos dela foram cancelados; reconectar não reativa nada. */
    AccountDisconnected,

    /** Conta exige nova autenticação antes de qualquer efeito. */
    AccountReauthRequired,

    /** Conta indisponível no provedor agora (erro ou manutenção). */
    AccountUnavailable,
}

/** Situação da conta no instante da decisão. Vem do estado já publicado pelo app, nunca de leitura sob lock. */
enum class AccountStanding { Usable, Paused, Disconnected, ReauthRequired, Unavailable }

sealed interface AutonomyDecision {
    data object Allow : AutonomyDecision
    data object RequireApproval : AutonomyDecision
    data class Block(val reason: BlockReason) : AutonomyDecision
}

/**
 * Identidade de uma ação. Dois valores iguais descrevem a mesma ação; qualquer diferença em argumentos,
 * revisão do alvo ou origem invalida uma aprovação dada à outra. Só [ActionRequest] cria identidades: quem
 * chama nunca informa o hash dos argumentos, ele é calculado a partir dos argumentos reais.
 */
class ActionIdentity internal constructor(
    val sessionId: String,
    val account: AccountRef,
    val projectId: String?,
    val kind: ActionKind,
    val target: String,
    val argumentsHash: String,
    /** Revisão do alvo esperada pela ação. O executor confere esta revisão no próprio efeito. */
    val targetRevision: String,
    /**
     * Só código originado de toque ou texto do usuário pode marcar isto. Nunca resposta da IA, arquivo ou
     * adaptador. Padrão falso: sem marca, a ação nunca é automática no Avançado.
     */
    val requestedByUser: Boolean,
) {
    fun isComplete(): Boolean = sessionId.isNotBlank() &&
        account.providerId.isNotBlank() &&
        account.accountId.isNotBlank() &&
        !projectId.isNullOrBlank() &&
        target.isNotBlank() &&
        argumentsHash.isNotBlank() &&
        targetRevision.isNotBlank()

    /** Hash estável da identidade inteira (sem a apresentação, que [ActionRequest] acrescenta). */
    val fingerprint: String
        get() = digest(
            sessionId, account.providerId, account.accountId, projectId.orEmpty(), kind.name,
            target, argumentsHash, targetRevision, requestedByUser.toString(),
        )

    companion object {
        internal fun hashArguments(arguments: String): String = sha256(arguments)
    }
}

/**
 * Pedido de um efeito: identidade, argumentos reais e apresentação, tudo fixado na criação. O hash dos
 * argumentos é calculado aqui, dentro da requisição, e a aprovação vale para o [fingerprint] que inclui a
 * apresentação. [arguments] é o que o executor usa: nunca entra em snapshot, log ou toString.
 *
 * [available] é falso quando a operação não existe nesta versão ou nesta conta.
 */
class ActionRequest(
    sessionId: String,
    account: AccountRef,
    projectId: String?,
    kind: ActionKind,
    target: String,
    targetRevision: String,
    /** Só código originado de toque ou texto do usuário pode marcar isto. Nunca resposta da IA. Padrão falso. */
    requestedByUser: Boolean = false,
    val arguments: String,
    val presentation: ActionPresentation?,
    val available: Boolean = true,
) {
    val identity: ActionIdentity = ActionIdentity(
        sessionId = sessionId,
        account = account,
        projectId = projectId,
        kind = kind,
        target = target,
        argumentsHash = ActionIdentity.hashArguments(arguments),
        targetRevision = targetRevision,
        requestedByUser = requestedByUser,
    )

    /** Chave da aprovação: identidade mais apresentação. Mudar qualquer um dos dois invalida a aprovação dada. */
    val fingerprint: String = digest(identity.fingerprint, presentation?.contentDigest().orEmpty())

    override fun toString(): String = "ActionRequest(${identity.kind}, conteúdo oculto)"
}

/** Escopo concedido pelo usuário: contas e projetos autorizados. Vazio nesta versão (projetos chegam em A8a). */
data class ScopeGrant(val account: AccountRef, val projectIds: Set<String>) {
    fun covers(identity: ActionIdentity): Boolean = identity.account == account && identity.projectId != null && identity.projectId in projectIds
}

/**
 * Única função de decisão da autonomia. Na dúvida nunca permite: conta fora de uso, ação desconhecida,
 * indisponível, fora do escopo, com identidade incompleta ou sem apresentação (quando exigiria aprovação) é
 * bloqueada; as demais confirmam ou passam conforme a matriz.
 *
 * Matriz: leitura é automática; editar e testar pedem confirmação só no Supervisionado; commit, branch,
 * push e PR pedem confirmação, exceto no Avançado quando o usuário solicitou; exclusão de dados, ampliação
 * de escopo, merge, exclusão de branch, workflow com efeito externo, tag e release sempre pedem confirmação.
 */
object AutonomyPolicy {
    fun decide(
        mode: AutonomyMode,
        request: ActionRequest,
        inScope: Boolean,
        standing: AccountStanding = AccountStanding.Usable,
    ): AutonomyDecision {
        val identity = request.identity
        when (standing) {
            AccountStanding.Usable -> Unit
            AccountStanding.Paused -> return AutonomyDecision.Block(BlockReason.AccountPaused)
            AccountStanding.Disconnected -> return AutonomyDecision.Block(BlockReason.AccountDisconnected)
            AccountStanding.ReauthRequired -> return AutonomyDecision.Block(BlockReason.AccountReauthRequired)
            AccountStanding.Unavailable -> return AutonomyDecision.Block(BlockReason.AccountUnavailable)
        }
        if (!request.available) return AutonomyDecision.Block(BlockReason.Unavailable)
        if (identity.kind == ActionKind.Unknown) return AutonomyDecision.Block(BlockReason.UnknownAction)
        if (!identity.isComplete()) return AutonomyDecision.Block(BlockReason.IdentityIncomplete)
        // Ampliar escopo é justamente pedir o que ainda não foi concedido: a confirmação é a concessão.
        if (!inScope && identity.kind != ActionKind.ExpandScope) return AutonomyDecision.Block(BlockReason.OutOfScope)
        val automatic = when (identity.kind) {
            ActionKind.ReadProject -> true
            ActionKind.EditReversible, ActionKind.RunIsolatedTest -> mode != AutonomyMode.Supervised
            ActionKind.Commit, ActionKind.CreateBranch, ActionKind.Push, ActionKind.OpenPullRequest ->
                mode == AutonomyMode.Advanced && identity.requestedByUser
            ActionKind.DeleteData, ActionKind.ExpandScope, ActionKind.Merge, ActionKind.DeleteBranch,
            ActionKind.ExternalWorkflow, ActionKind.CreateTag, ActionKind.PublishRelease,
            ActionKind.Unknown,
            -> false
        }
        if (automatic) return AutonomyDecision.Allow
        // Sem apresentação completa não há o que mostrar para aprovar: bloqueia em vez de pedir às cegas.
        if (request.presentation?.isComplete() != true) return AutonomyDecision.Block(BlockReason.PresentationIncomplete)
        return AutonomyDecision.RequireApproval
    }
}

internal fun digest(vararg parts: String): String = sha256(parts.joinToString("\u001F"))

internal fun sha256(text: String): String = MessageDigest.getInstance("SHA-256").digest(text.toByteArray(Charsets.UTF_8))
    .joinToString("") { "%02x".format(it) }
