package io.github.playertwo1.promptlens.ui.swarm

import androidx.activity.compose.BackHandler
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.res.stringResource
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.navigation.NavGraphBuilder
import androidx.navigation.NavHostController
import androidx.navigation.compose.composable
import io.github.playertwo1.promptlens.AppGraph
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.agent.AgentUseCases
import io.github.playertwo1.promptlens.agent.ModelsResult
import io.github.playertwo1.promptlens.core.MAX_QUICK_TEXT_CHARS
import io.github.playertwo1.promptlens.library.LibraryRepository
import io.github.playertwo1.promptlens.navigation.LensDestination
import io.github.playertwo1.promptlens.navigation.LensRoutes
import io.github.playertwo1.promptlens.swarm.ArtifactRef
import io.github.playertwo1.promptlens.swarm.RoutineVariantApplication
import io.github.playertwo1.promptlens.swarm.RoutineVariantError
import io.github.playertwo1.promptlens.swarm.SwarmHub
import io.github.playertwo1.promptlens.swarm.SwarmProject
import io.github.playertwo1.promptlens.swarm.belongsTo
import io.github.playertwo1.promptlens.swarm.SwarmRun
import io.github.playertwo1.promptlens.swarm.SwarmStart
import io.github.playertwo1.promptlens.swarm.crewPlan
import io.github.playertwo1.promptlens.swarm.pilotRoutine
import io.github.playertwo1.promptlens.ui.agent.SendToAgentConfirm
import io.github.playertwo1.promptlens.ui.components.LensProgress
import io.github.playertwo1.promptlens.ui.navigation.DetailFrame
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch

/** Telas do enxame dentro do grafo de Agentes. */
internal fun NavGraphBuilder.swarmRoutes(
    navController: NavHostController,
    graph: AppGraph,
    onOpenSettings: () -> Unit,
    onOpenAccounts: () -> Unit,
    onOpenEditor: () -> Unit,
) {
    val hub = graph.swarm
    val back: () -> Unit = { navController.popBackStack() }

    composable(LensRoutes.ENXAME_MODO) {
        val draft by hub.draft.collectAsStateWithLifecycle()
        val variants by hub.variants.collectAsStateWithLifecycle()
        val projects by graph.projects.state.collectAsStateWithLifecycle()
        val activeProject = projects.activeProject?.let { SwarmProject(it.id, it.name) }
        var observedProject by remember { mutableStateOf(activeProject) }
        LaunchedEffect(activeProject) {
            if (activeProject != observedProject) {
                observedProject = activeProject
                hub.project = activeProject
            }
        }
        // Depois da morte do processo não há plano em montagem para mostrar.
        LaunchedEffect(Unit) { if (hub.draft.value == null) navController.popBackStack() }
        DetailFrame(title = stringResource(R.string.area_agentes), onBack = back, onOpenSettings = onOpenSettings) {
            draft?.let {
                SwarmModeContent(
                    draft = it,
                    newId = hub::newId,
                    onEdit = hub::editDraft,
                    onDefine = { navController.navigate(LensRoutes.ENXAME_PLANO) { launchSingleTop = true } },
                    onBack = back,
                    variants = variants,
                )
            }
        }
    }

    composable(LensRoutes.ENXAME_PLANO) {
        val draft by hub.draft.collectAsStateWithLifecycle()
        val accounts = rememberSwarmAccounts(graph.agents, hub)
        val projects by graph.projects.state.collectAsStateWithLifecycle()
        val activeProject = projects.activeProject?.let { SwarmProject(it.id, it.name) }
        var observedProject by remember { mutableStateOf(activeProject) }
        LaunchedEffect(activeProject) {
            if (activeProject != observedProject) {
                observedProject = activeProject
                hub.project = activeProject
            }
        }
        val scope = rememberCoroutineScope()
        var starting by remember { mutableStateOf(false) }
        var refusal by remember { mutableStateOf<SwarmStart?>(null) }
        var variantNoticeRes by remember { mutableStateOf<Int?>(null) }
        LaunchedEffect(Unit) { if (hub.draft.value == null) navController.popBackStack() }
        DetailFrame(title = stringResource(R.string.area_agentes), onBack = back, onOpenSettings = onOpenSettings) {
            val current = draft ?: return@DetailFrame
            if (accounts == null) {
                LensProgress(fraction = null)
                return@DetailFrame
            }
            val variants by hub.variants.collectAsStateWithLifecycle()
            val variantsUnreadable by hub.variantsUnreadable.collectAsStateWithLifecycle()
            SwarmPlanContent(
                draft = current,
                accounts = accounts,
                starting = starting,
                refusal = refusal,
                newId = hub::newId,
                onEdit = { change ->
                    refusal = null
                    variantNoticeRes = null
                    hub.editDraft(change)
                },
                onStart = {
                    if (!starting) {
                        starting = true
                        // O hub e a navegação só podem ser tocados na thread principal.
                        scope.launch(Dispatchers.Main.immediate) {
                            when (val result = hub.start()) {
                                is SwarmHub.Result.Started -> navController.navigate(LensRoutes.swarmRunRoute(result.id)) {
                                    popUpTo(LensRoutes.ENXAME_MODO) { inclusive = true }
                                }
                                is SwarmHub.Result.Refused -> {
                                    refusal = result.reason
                                    starting = false
                                }
                            }
                        }
                    }
                },
                onOpenAccounts = onOpenAccounts,
                onBack = back,
                variants = variants,
                variantsUnreadable = variantsUnreadable,
                variantNoticeRes = variantNoticeRes,
                onApplyVariant = { variant, budget ->
                    variantNoticeRes = null
                    scope.launch(Dispatchers.Main.immediate) {
                        val baseSpec = pilotRoutine()
                        when (val res = hub.saveRoutineVariant(
                            base = baseSpec,
                            variant = variant,
                            isPrivate = current.isPrivate,
                            subroutines = current.plan.routine?.subroutines.orEmpty(),
                            maxCallsBudget = budget,
                        )) {
                            is RoutineVariantApplication.Applied -> {
                                hub.editDraft { it.withAppliedRoutineSpec(res.spec) }
                            }
                            is RoutineVariantApplication.Rejected -> {
                                variantNoticeRes = if (RoutineVariantError.VariantsUnreadable in res.errors) {
                                    R.string.swarm_variant_unreadable
                                } else {
                                    R.string.swarm_variant_save_failed
                                }
                            }
                        }
                    }
                },
                onUndoVariant = { routineId, proj, isPrivateOnly ->
                    variantNoticeRes = null
                    if (isPrivateOnly) {
                        hub.editDraft { it.withAppliedRoutineSpec(pilotRoutine()) }
                    } else {
                        scope.launch(Dispatchers.Main.immediate) {
                            if (hub.deleteRoutineVariant(routineId, proj)) {
                                hub.editDraft { it.withAppliedRoutineSpec(pilotRoutine()) }
                            } else {
                                variantNoticeRes = if (hub.variantsUnreadable.value) {
                                    R.string.swarm_variant_unreadable
                                } else {
                                    R.string.swarm_variant_undo_failed
                                }
                            }
                        }
                    }
                },
                onRebuildVariant = { spec ->
                    variantNoticeRes = null
                    hub.editDraft { it.withAppliedRoutineSpec(spec) }
                },
            )
        }
    }

    composable(LensRoutes.ENXAME) { entry ->
        val id = entry.arguments?.getString("id").orEmpty()
        RunScreen(navController, graph, id, onOpenSettings, onOpenEditor) { run, onInsert, onContinue, save ->
            val projects by graph.projects.state.collectAsStateWithLifecycle()
            SwarmRunContent(
                run = run,
                isPrivate = hub.isPrivate(id),
                actions = SwarmRunActions(
                    onPause = { hub.pause(id) },
                    onResume = { hub.resume(id) },
                    onCancel = { hub.cancel(id) },
                    onRetry = { hub.retry(id, it) },
                    onAnswer = { hub.answer(id, it) },
                    onAddRound = { hub.addRound(id) },
                    onDelete = { hub.delete(id) },
                    otherProject = !run.plan.belongsTo(projects.activeProject?.let { SwarmProject(it.id, it.name) }),
                ),
                onOpenArtifact = { navController.openArtifact(id, it) },
                onInsert = onInsert,
                onContinue = onContinue,
                save = save,
                onBack = back,
                onOpenSettings = onOpenSettings,
            )
        }
    }

    composable(LensRoutes.ENXAME_ARTEFATO) { entry ->
        val id = entry.arguments?.getString("id").orEmpty()
        val ref = ArtifactRef(
            entry.arguments?.getString("artefato").orEmpty(),
            entry.arguments?.getString("versao")?.toIntOrNull() ?: 0,
        )
        RunScreen(navController, graph, id, onOpenSettings, onOpenEditor) { run, onInsert, onContinue, save ->
            SwarmArtifactContent(
                run = run,
                ref = ref,
                onOpenArtifact = { navController.openArtifact(id, it) },
                onInsert = onInsert,
                onContinue = onContinue,
                save = save,
                onBack = back,
                onOpenSettings = onOpenSettings,
            )
        }
    }
}

private fun NavHostController.openArtifact(runId: String, ref: ArtifactRef) =
    navigate(LensRoutes.swarmArtifactRoute(runId, ref.artifactId, ref.version)) { launchSingleTop = true }

/** O que as telas de execução e de entrega têm em comum: achar a execução, inserir e continuar. */
@Composable
private fun RunScreen(
    navController: NavHostController,
    graph: AppGraph,
    runId: String,
    onOpenSettings: () -> Unit,
    onOpenEditor: () -> Unit,
    content: @Composable (
        run: SwarmRun,
        onInsert: (String) -> Unit,
        onContinue: ((String) -> Unit)?,
        save: SwarmSave,
    ) -> Unit,
) {
    val runs by graph.swarm.runs.collectAsStateWithLifecycle()
    val loaded by graph.swarm.loaded.collectAsStateWithLifecycle()
    val run = runs[runId]
    val projects by graph.projects.state.collectAsStateWithLifecycle()
    SideEffect { graph.swarm.project = projects.activeProject?.let { SwarmProject(it.id, it.name) } }
    var continuing by remember { mutableStateOf<String?>(null) }
    val library by graph.library.state.collectAsStateWithLifecycle()
    // Apagada ou desconhecida: volta para Agentes.
    LaunchedEffect(loaded, run == null) {
        if (loaded && run == null) navController.popBackStack(LensDestination.Agentes.id, inclusive = false)
    }
    if (run == null) {
        if (!loaded) LensProgress(fraction = null)
        return
    }
    val text = continuing
    if (text != null) {
        BackHandler { continuing = null }
        DetailFrame(title = stringResource(R.string.area_agentes), onBack = { continuing = null }, onOpenSettings = onOpenSettings) {
            SendToAgentConfirm(
                useCases = graph.agents,
                text = text,
                onCancel = { continuing = null },
                onSent = { id ->
                    continuing = null
                    navController.navigate(LensRoutes.conversaRoute(id)) { launchSingleTop = true }
                },
            )
        }
        return
    }
    content(
        run,
        { result ->
            // Como na proposta de uma skill: o texto anterior do editor fica em Desfazer.
            graph.editor.replaceText(result)
            onOpenEditor()
        },
        if (graph.swarm.isPrivate(runId)) null else ({ result -> continuing = result }),
        SwarmSave(save = { text -> saveAsPrompt(graph.library, run.plan.goal, text) }, diskFailed = library.saveFailed),
    )
}

/** Ação explícita da pessoa, por isso vale também na execução privada. */
private fun saveAsPrompt(library: LibraryRepository, goal: String, text: String): Boolean {
    // A Biblioteca cortaria um texto longo demais sem avisar.
    if (text.length > MAX_QUICK_TEXT_CHARS) return false
    val id = library.savePrompt(null, promptTitle(goal), text) ?: return false
    return library.state.value.quick.prompts.any { it.id == id }
}

/**
 * Contas prontas com os modelos que o provedor confirmou; nulo enquanto carrega. Plano ainda sem equipe
 * começa na conta escolhida para o enxame ou, sem ela, para a conversa.
 */
@Composable
private fun rememberSwarmAccounts(useCases: AgentUseCases, hub: SwarmHub): List<SwarmAccount>? {
    val titles = rememberCrewTitles()
    val restored by useCases.restored.collectAsStateWithLifecycle()
    val ready by remember(useCases) { useCases.readyAccounts() }.collectAsStateWithLifecycle(initialValue = null)
    var accounts by remember { mutableStateOf<List<SwarmAccount>?>(null) }
    LaunchedEffect(restored, ready) {
        val list = ready?.takeIf { restored } ?: return@LaunchedEffect
        val loaded = list.map {
            SwarmAccount(it.ref, it.displayName, (useCases.modelsOf(it.ref) as? ModelsResult.Loaded)?.models.orEmpty())
        }
        val choice = useCases.swarmChoice().takeIf { it.account != null } ?: useCases.conversationChoice()
        val seat = seatOf(choice, loaded)
        if (seat != null) {
            hub.editDraft {
                if (it.plan.tasks.isEmpty()) it.copy(plan = crewPlan(it.plan, it.plan.mode, seat, hub::newId, titles)) else it
            }
        }
        accounts = loaded
    }
    return accounts
}
