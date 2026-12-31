package io.github.playertwo1.promptlens.ui.swarm

import androidx.activity.compose.BackHandler
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.res.stringResource
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.navigation.NavGraphBuilder
import androidx.navigation.NavHostController
import androidx.navigation.compose.composable
import io.github.playertwo1.promptlens.AppGraph
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.core.MAX_QUICK_TEXT_CHARS
import io.github.playertwo1.promptlens.editor.PromptEnvelopeSupport
import io.github.playertwo1.promptlens.library.LibraryRepository
import io.github.playertwo1.promptlens.navigation.LensDestination
import io.github.playertwo1.promptlens.navigation.LensRoutes
import io.github.playertwo1.promptlens.swarm.ArtifactRef
import io.github.playertwo1.promptlens.swarm.SwarmProject
import io.github.playertwo1.promptlens.swarm.SwarmPromptEnhancer
import io.github.playertwo1.promptlens.swarm.SwarmRun
import io.github.playertwo1.promptlens.ui.agent.SendToAgentConfirm
import io.github.playertwo1.promptlens.ui.components.LensProgress
import io.github.playertwo1.promptlens.ui.navigation.DetailFrame

/** Telas do enxame dentro do grafo de Agentes. */
internal fun NavGraphBuilder.swarmRoutes(
    navController: NavHostController,
    graph: AppGraph,
    onOpenSettings: () -> Unit,
    onOpenEditor: () -> Unit,
) {
    val back: () -> Unit = { navController.popBackStack() }
    swarmTemplateRoute(navController, graph, back, onOpenSettings)
    swarmPlanRoute(navController, graph, back, onOpenSettings, onOpenEditor)
    swarmRunRoute(navController, graph, back, onOpenSettings, onOpenEditor)
    swarmArtifactRoute(navController, graph, back, onOpenSettings, onOpenEditor)
}

private fun NavGraphBuilder.swarmTemplateRoute(
    navController: NavHostController,
    graph: AppGraph,
    back: () -> Unit,
    onOpenSettings: () -> Unit,
) {
    val hub = graph.swarm
    composable(LensRoutes.ENXAME_MODO) {
        val draft by hub.draft.collectAsStateWithLifecycle()
        val storedPrompt by hub.promptDraft.collectAsStateWithLifecycle()
        val parked by graph.swarmPlans.parked.collectAsStateWithLifecycle()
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
        DisposableEffect(hub) {
            onDispose { hub.flushPromptDraft() }
        }
        val current = draft
        DetailFrame(title = stringResource(R.string.area_agentes), onBack = back, onOpenSettings = onOpenSettings) {
            current?.let {
                val initialDraft = { swarmPromptDraftFrom(it, defaultTemplateFor(it.plan.mode)) }
                val promptDraft = storedPrompt?.takeIf { pair -> pair.first == it.plan.id }?.second
                    ?: initialDraft()
                LaunchedEffect(it.plan.id) {
                    hub.ensurePromptDraft(it.plan.id, initialDraft)
                }
                SwarmTemplateSelectorContent(
                    selected = promptDraft.template,
                    projectName = it.plan.projectName,
                    contextCount = it.plan.context.size,
                    onSelect = { tpl ->
                        hub.editPromptDraft(it.plan.id, initialDraft) { prev -> prev.copy(template = tpl) }
                    },
                    onContinue = {
                        hub.ensurePromptDraft(it.plan.id, initialDraft)
                        navController.navigate(LensRoutes.ENXAME_PLANO) { launchSingleTop = true }
                    },
                    onBack = back,
                    parked = parked,
                    onResume = { id ->
                        if (graph.swarmPlans.resume(id)) navController.navigate(LensRoutes.ENXAME_PLANO) { launchSingleTop = true }
                    },
                )
            }
        }
    }
}

private fun NavGraphBuilder.swarmPlanRoute(
    navController: NavHostController,
    graph: AppGraph,
    back: () -> Unit,
    onOpenSettings: () -> Unit,
    onOpenEditor: () -> Unit,
) {
    val hub = graph.swarm
    composable(LensRoutes.ENXAME_PLANO) {
        val draft by hub.draft.collectAsStateWithLifecycle()
        val storedPrompt by hub.promptDraft.collectAsStateWithLifecycle()
        val projects by graph.projects.state.collectAsStateWithLifecycle()
        val activeProject = projects.activeProject?.let { SwarmProject(it.id, it.name) }
        var observedProject by remember { mutableStateOf(activeProject) }
        LaunchedEffect(activeProject) {
            if (activeProject != observedProject) {
                observedProject = activeProject
                hub.project = activeProject
            }
        }
        var saveStatus by remember { mutableStateOf(SwarmPromptSaveStatus.Idle) }
        val generation by graph.swarmGeneration.state.collectAsStateWithLifecycle()
        val enhancer = remember(graph.improver) { SwarmPromptEnhancer(graph.improver) }
        val lang = remember { promptLangTag() }
        LaunchedEffect(Unit) { if (hub.draft.value == null) navController.popBackStack() }
        DisposableEffect(hub) {
            onDispose { hub.flushPromptDraft() }
        }
        DetailFrame(title = stringResource(R.string.area_agentes), onBack = back, onOpenSettings = onOpenSettings) {
            val current = draft ?: return@DetailFrame
            val initialDraft = { swarmPromptDraftFrom(current, defaultTemplateFor(current.plan.mode)) }
            val promptDraft = storedPrompt?.takeIf { pair -> pair.first == current.plan.id }?.second
                ?: initialDraft()
            LaunchedEffect(current.plan.id) {
                hub.ensurePromptDraft(current.plan.id, initialDraft)
            }
            val dynamic = rememberSaveable(current.plan.id, saver = SwarmDynamicState.saver(current.isPrivate)) {
                graph.swarmPlans.formOf(current.plan.id) ?: SwarmDynamicState()
            }
            // Editar o resultado ou gerar outro invalida o aviso de "salvo".
            LaunchedEffect(dynamic.markdown) { saveStatus = SwarmPromptSaveStatus.Idle }
            val own = generation[current.plan.id]
            SideEffect {
                dynamic.generating = own?.busy == true
                graph.swarmPlans.keepForm(current.plan.id, dynamic)
            }
            // O resultado é entregue ao plano que o pediu, mesmo que a tela tenha saído e voltado.
            LaunchedEffect(current.plan.id, own?.result) {
                graph.swarmGeneration.consume(current.plan.id)?.let(dynamic::apply)
            }
            SwarmPromptBuilderContent(
                draft = promptDraft,
                leftOut = current.leftOut,
                saveStatus = saveStatus,
                onEdit = { change ->
                    saveStatus = SwarmPromptSaveStatus.Idle
                    hub.editPromptDraft(current.plan.id, initialDraft, change)
                },
                onGenerate = {
                    if (dynamic.canGenerate(promptDraft.goal)) {
                        val mode = dynamic.selection(promptDraft.template)
                        val adjustment = dynamic.adjustment
                        graph.swarmGeneration.start(current.plan.id) { publish ->
                            enhancer.enhance(promptDraft, mode, adjustment, lang, onPartial = publish)
                        }
                    }
                },
                onCancel = { graph.swarmGeneration.cancel(current.plan.id) },
                partial = PromptEnvelopeSupport.partialPrompt(own?.partial.orEmpty()),
                onOpenInEditor = { prompt ->
                    graph.editor.replaceText(prompt)
                    onOpenEditor()
                },
                onSaveQuickPrompt = { title, prompt ->
                    saveStatus = evaluateQuickSaveStatus(
                        textLength = prompt.length,
                        maxChars = MAX_QUICK_TEXT_CHARS,
                        saveResult = { saveAsPrompt(graph.library, title, prompt) },
                    )
                },
                onBack = back,
                state = dynamic,
            )
        }
    }
}

private fun NavGraphBuilder.swarmRunRoute(
    navController: NavHostController,
    graph: AppGraph,
    back: () -> Unit,
    onOpenSettings: () -> Unit,
    onOpenEditor: () -> Unit,
) {
    val hub = graph.swarm
    composable(LensRoutes.ENXAME) { entry ->
        val id = entry.arguments?.getString("id").orEmpty()
        RunScreen(navController, graph, id, onOpenSettings, onOpenEditor) { run, onInsert, onContinue, save ->
            SwarmRunContent(
                run = run,
                isPrivate = hub.isPrivate(id),
                actions = SwarmRunActions(onDelete = { hub.delete(id) }),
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

private fun NavGraphBuilder.swarmArtifactRoute(
    navController: NavHostController,
    graph: AppGraph,
    back: () -> Unit,
    onOpenSettings: () -> Unit,
    onOpenEditor: () -> Unit,
) {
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

private fun NavHostController.openArtifact(runId: String, ref: ArtifactRef) = navigate(LensRoutes.swarmArtifactRoute(runId, ref.artifactId, ref.version)) { launchSingleTop = true }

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
