package io.github.playertwo1.promptlens.ui.swarm

import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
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

/** Portas de entrada do enxame para as telas do app. Nulo fora da navegação (balão). */
class SwarmHost(
    val hub: SwarmHub,
    /** Abre o criador de prompt de enxame sem objetivo inicial, mantendo o projeto ativo. */
    val openStandalone: () -> Unit,
    /** O texto do editor vira o objetivo; os anexos dele, o contexto. */
    val openFromEditor: () -> Unit,
    /** A conversa vira o contexto do plano. Conversa privada gera execução que não é guardada. */
    val openFromConversation: (ChatSession) -> Unit,
    /** Um pedido pronto da conversa vira o objetivo. Nada é enviado até a pessoa iniciar a execução. */
    val openWithGoal: (ChatSession, String) -> Unit,
    val openRun: (String) -> Unit,
)

val LocalSwarmHost = staticCompositionLocalOf<SwarmHost?> { null }

@Composable
internal fun rememberSwarmHost(graph: AppGraph, navController: NavHostController): SwarmHost {
    val resources = LocalResources.current
    return remember(graph, navController, resources) {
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
                val projectId = graph.agents.activeProjectId()
                graph.openDraft("editor|$projectId|$goal|${draft.attachments.map { it.id }}") {
                    newDraft(
                        hub = graph.swarm,
                        goal = goal,
                        context = emptyList(),
                        attachments = draft.attachments,
                        projectName = graph.agents.activeProjectName(),
                        projectId = projectId,
                    )
                }
                navigateToArea(navController, LensDestination.Agentes)
                navController.popBackStack(LensDestination.Agentes.id, inclusive = false)
                navController.navigate(LensRoutes.ENXAME_MODO) { launchSingleTop = true }
            },
            openFromConversation = { session ->
                graph.openDraft("conversa|${session.id}|${session.revision}") {
                    val turns = graph.sessions.transferPreview(session).joinToString("\n\n") { turn ->
                        val role = if (turn.role == AgentRole.User) R.string.switch_role_user else R.string.switch_role_agent
                        "${resources.getString(role)}: ${turn.text}"
                    }
                    // Um item por conversa. O id não é de fonte, então o portão de fontes não o confere.
                    val talk = turns.takeIf { it.isNotEmpty() }?.let {
                        SwarmContext(
                            id = "conversa:${session.id}",
                            name = session.title.ifEmpty { resources.getString(R.string.swarm_context_chat) },
                            text = it,
                        )
                    }
                    newDraft(
                        hub = graph.swarm,
                        goal = "",
                        context = listOfNotNull(talk),
                        attachments = session.draftAttachments,
                        projectName = session.projectName,
                        projectId = session.projectId,
                        originAccount = session.account,
                        isPrivate = session.isPrivate,
                    )
                }
                navController.navigate(LensRoutes.ENXAME_MODO) { launchSingleTop = true }
            },
            openWithGoal = { session, goal ->
                graph.openDraft("pedido|${session.id}|$goal") {
                    newDraft(
                        hub = graph.swarm,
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

private fun newDraft(
    hub: SwarmHub,
    goal: String,
    context: List<SwarmContext>,
    attachments: List<Attachment>,
    projectName: String?,
    projectId: String?,
    originAccount: AccountRef? = null,
    isPrivate: Boolean = false,
    contextOf: (Attachment) -> SwarmContext? = ::contextOf,
) = newDraft(
    id = hub.newId(),
    goal = goal,
    context = context,
    attachments = attachments,
    projectName = projectName,
    projectId = projectId,
    originAccount = originAccount,
    isPrivate = isPrivate,
    contextOf = contextOf,
)

private fun newDraft(
    id: String,
    goal: String,
    context: List<SwarmContext>,
    attachments: List<Attachment>,
    projectName: String?,
    projectId: String?,
    originAccount: AccountRef? = null,
    isPrivate: Boolean = false,
    contextOf: (Attachment) -> SwarmContext? = ::contextOf,
) = SwarmDraft(
    plan = SwarmPlan(
        id = id,
        version = 1,
        mode = SwarmMode.Parallel,
        goal = goal,
        budget = SwarmBudget(maxCalls = 4, maxConcurrency = 2, maxIterations = 2),
        tasks = emptyList(),
        context = context + attachments.mapNotNull(contextOf),
        projectName = projectName,
        projectId = projectId,
    ),
    originAccount = originAccount,
    isPrivate = isPrivate,
    leftOut = attachments.filter { contextOf(it) == null }.map { it.name },
)

/** Mesmo mascaramento de anexo da conversa; o id vai junto para o portão de fontes valer. */
private fun contextOf(attachment: Attachment): SwarmContext? = runCatching {
    SwarmContext(attachment.id, attachment.name, redactAttachmentDetailed(attachment.name, attachment.text).text)
}.getOrNull()
