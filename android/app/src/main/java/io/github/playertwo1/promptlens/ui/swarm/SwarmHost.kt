package io.github.playertwo1.promptlens.ui.swarm

import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.platform.LocalResources
import androidx.navigation.NavHostController
import io.github.playertwo1.promptlens.AppGraph
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AgentRole
import io.github.playertwo1.promptlens.agent.ChatSession
import io.github.playertwo1.promptlens.core.redactAttachmentDetailed
import io.github.playertwo1.promptlens.editor.Attachment
import io.github.playertwo1.promptlens.navigation.LensDestination
import io.github.playertwo1.promptlens.navigation.LensRoutes
import io.github.playertwo1.promptlens.swarm.SwarmBudget
import io.github.playertwo1.promptlens.swarm.SwarmContext
import io.github.playertwo1.promptlens.swarm.SwarmDraft
import io.github.playertwo1.promptlens.swarm.SwarmHub
import io.github.playertwo1.promptlens.swarm.SwarmMode
import io.github.playertwo1.promptlens.swarm.SwarmPlan
import io.github.playertwo1.promptlens.ui.navigation.navigateToArea
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import kotlinx.coroutines.plus
import kotlinx.coroutines.withContext

/** Portas de entrada do enxame para as telas do app. Nulo fora da navegação (balão). */
class SwarmHost(
    val hub: SwarmHub,
    /** Abre o criador de prompt de enxame sem objetivo inicial, mantendo o projeto ativo. */
    val openStandalone: () -> Unit,
    /** O texto do editor vira o objetivo; os anexos dele, o contexto. */
    val openFromEditor: () -> Unit,
    /** A conversa vira o contexto do plano no criador de prompts. Conversa privada mantém o rascunho apenas em memória. */
    val openFromConversation: (ChatSession) -> Unit,
    /** Um pedido pronto da conversa vira o objetivo no criador de prompts (nunca inicia agentes). */
    val openWithGoal: (ChatSession, String) -> Unit,
    val openRun: (String) -> Unit,
)

val LocalSwarmHost = staticCompositionLocalOf<SwarmHost?> { null }

@Composable
internal fun rememberSwarmHost(graph: AppGraph, navController: NavHostController): SwarmHost {
    val resources = LocalResources.current
    val scope = rememberCoroutineScope()
    // O NavController só pode ser usado na thread principal, qualquer que seja o contexto da composição.
    val loader = remember(scope) { SwarmDraftLoader(scope = scope + Dispatchers.Main.immediate) }
    return remember(graph, navController, resources, loader) {
        SwarmHost(
            hub = graph.swarm,
            openStandalone = {
                val projectId = graph.agents.activeProjectId()
                graph.openDraft(standaloneDraftSeed(projectId)) {
                    newStandaloneDraft(
                        id = graph.swarm.newId(),
                        projectName = graph.agents.activeProjectName(),
                        projectId = projectId,
                    )
                }
                navController.navigate(LensRoutes.ENXAME_MODO) { launchSingleTop = true }
            },
            openFromEditor = {
                val draft = graph.editor.state.value.draft
                val goal = draft.text.trim()
                val attachments = draft.attachments
                val projectId = graph.agents.activeProjectId()
                val projectName = graph.agents.activeProjectName()
                val seed = "editor|$projectId|$goal|${attachments.map { it.id }}"
                loader.open(
                    hasMatchingDraft = { graph.swarm.draft.value != null && graph.swarmDraftSeed == seed },
                    buildDraft = {
                        newDraft(
                            id = graph.swarm.newId(),
                            goal = goal,
                            context = emptyList(),
                            attachments = attachments,
                            projectName = projectName,
                            projectId = projectId,
                        )
                    },
                    applyDraft = { built ->
                        graph.swarm.setDraft(built)
                        graph.swarmDraftSeed = seed
                    },
                    navigate = {
                        navigateToArea(navController, LensDestination.Agentes)
                        navController.popBackStack(LensDestination.Agentes.id, inclusive = false)
                        navController.navigate(LensRoutes.ENXAME_MODO) { launchSingleTop = true }
                    },
                )
            },
            openFromConversation = { session ->
                val seed = "conversa|${session.id}|${session.revision}"
                val userLabel = resources.getString(R.string.switch_role_user)
                val agentLabel = resources.getString(R.string.switch_role_agent)
                val defaultChatName = resources.getString(R.string.swarm_context_chat)
                loader.open(
                    hasMatchingDraft = { graph.swarm.draft.value != null && graph.swarmDraftSeed == seed },
                    buildDraft = {
                        val turns = graph.sessions.transferPreview(session).joinToString("\n\n") { turn ->
                            val role = if (turn.role == AgentRole.User) userLabel else agentLabel
                            "$role: ${turn.text}"
                        }
                        // Um item por conversa. O id não é de fonte, então o portão de fontes não o confere.
                        val talk = turns.takeIf { it.isNotEmpty() }?.let {
                            SwarmContext(
                                id = "conversa:${session.id}",
                                name = session.title.ifEmpty { defaultChatName },
                                text = it,
                            )
                        }
                        newDraft(
                            id = graph.swarm.newId(),
                            goal = "",
                            context = listOfNotNull(talk),
                            attachments = session.draftAttachments,
                            projectName = session.projectName,
                            projectId = session.projectId,
                            originAccount = session.account,
                            isPrivate = session.isPrivate,
                        )
                    },
                    applyDraft = { built ->
                        graph.swarm.setDraft(built)
                        graph.swarmDraftSeed = seed
                    },
                    navigate = {
                        navController.navigate(LensRoutes.ENXAME_MODO) { launchSingleTop = true }
                    },
                )
            },
            openWithGoal = { session, goal ->
                graph.openDraft("pedido|${session.id}|$goal") {
                    newDraft(
                        id = graph.swarm.newId(),
                        goal = goal,
                        context = emptyList(),
                        attachments = emptyList(),
                        projectName = session.projectName,
                        projectId = session.projectId,
                        originAccount = session.account,
                        isPrivate = session.isPrivate,
                    )
                }
                navController.navigate(LensRoutes.ENXAME_MODO) { launchSingleTop = true }
            },
            openRun = { id -> navController.navigate(LensRoutes.swarmRunRoute(id)) { launchSingleTop = true } },
        )
    }
}

/** Coordena a montagem de rascunhos fora da thread principal com guarda contra toques repetidos. */
internal class SwarmDraftLoader(
    private val scope: CoroutineScope,
    private val workerDispatcher: CoroutineDispatcher = Dispatchers.Default,
) {
    private var activeJob: Job? = null

    fun open(
        hasMatchingDraft: () -> Boolean,
        buildDraft: () -> SwarmDraft,
        applyDraft: (SwarmDraft) -> Unit,
        navigate: () -> Unit,
    ) {
        if (activeJob?.isActive == true) return
        if (hasMatchingDraft()) {
            navigate()
            return
        }
        activeJob = scope.launch {
            val draft = withContext(workerDispatcher) { buildDraft() }
            applyDraft(draft)
            navigate()
        }
    }
}

/** Mesma origem sem mudança: o plano em montagem continua. */
private fun AppGraph.openDraft(seed: String, create: () -> SwarmDraft) {
    if (swarm.draft.value == null || swarmDraftSeed != seed) {
        swarm.setDraft(create())
        swarmDraftSeed = seed
    }
}

internal fun standaloneDraftSeed(projectId: String?): String = "standalone|$projectId"

internal fun newStandaloneDraft(
    id: String,
    projectName: String?,
    projectId: String?,
): SwarmDraft = newDraft(
    id = id,
    goal = "",
    context = emptyList(),
    attachments = emptyList(),
    projectName = projectName,
    projectId = projectId,
)

internal fun newDraft(
    id: String,
    goal: String,
    context: List<SwarmContext>,
    attachments: List<Attachment>,
    projectName: String?,
    projectId: String?,
    originAccount: AccountRef? = null,
    isPrivate: Boolean = false,
    contextOf: (Attachment) -> SwarmContext? = ::contextOf,
): SwarmDraft {
    val included = ArrayList<SwarmContext>(context.size + attachments.size)
    included.addAll(context)
    val leftOut = mutableListOf<String>()
    for (attachment in attachments) {
        val redacted = contextOf(attachment)
        if (redacted != null) {
            included.add(redacted)
        } else {
            leftOut.add(attachment.name)
        }
    }
    return SwarmDraft(
        plan = SwarmPlan(
            id = id,
            version = 1,
            mode = SwarmMode.Parallel,
            goal = goal,
            budget = SwarmBudget(maxCalls = 4, maxConcurrency = 2, maxIterations = 2),
            tasks = emptyList(),
            context = included,
            projectName = projectName,
            projectId = projectId,
        ),
        originAccount = originAccount,
        isPrivate = isPrivate,
        leftOut = leftOut,
    )
}

/** Mesmo mascaramento de anexo da conversa; o id vai junto para o portão de fontes valer. */
private fun contextOf(attachment: Attachment): SwarmContext? = runCatching {
    SwarmContext(attachment.id, attachment.name, redactAttachmentDetailed(attachment.name, attachment.text).text)
}.getOrNull()
