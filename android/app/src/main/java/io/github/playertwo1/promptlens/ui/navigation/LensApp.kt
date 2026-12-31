package io.github.playertwo1.promptlens.ui.navigation

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.add
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.exclude
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.navigation.NavDestination.Companion.hierarchy
import androidx.navigation.NavGraph.Companion.findStartDestination
import androidx.navigation.NavHostController
import androidx.navigation.NavType
import androidx.navigation.compose.NavHost
import androidx.navigation.compose.composable
import androidx.navigation.compose.currentBackStackEntryAsState
import androidx.navigation.compose.navigation
import androidx.navigation.compose.rememberNavController
import androidx.navigation.navArgument
import io.github.playertwo1.promptlens.AppGraph
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.agent.ProviderRegistry
import io.github.playertwo1.promptlens.agent.catalog.CatalogCapableAdapter
import io.github.playertwo1.promptlens.editor.EditorSession
import io.github.playertwo1.promptlens.editor.ImproveState
import io.github.playertwo1.promptlens.navigation.LensDestination
import io.github.playertwo1.promptlens.navigation.LensRoutes
import io.github.playertwo1.promptlens.project.ProjectRepositoryState
import io.github.playertwo1.promptlens.ui.agent.AgentesContent
import io.github.playertwo1.promptlens.ui.agent.ContasContent
import io.github.playertwo1.promptlens.ui.agent.ConversaContent
import io.github.playertwo1.promptlens.ui.agent.ProviderCatalogContent
import io.github.playertwo1.promptlens.ui.components.LensBrandHeader
import io.github.playertwo1.promptlens.ui.components.LensEmptyState
import io.github.playertwo1.promptlens.ui.components.LensListRow
import io.github.playertwo1.promptlens.ui.components.LensMotion
import io.github.playertwo1.promptlens.ui.components.LensSectionTitle
import io.github.playertwo1.promptlens.ui.components.LensShutter
import io.github.playertwo1.promptlens.ui.components.LensShutterState
import io.github.playertwo1.promptlens.ui.components.LensSubHeader
import io.github.playertwo1.promptlens.ui.components.LensTile
import io.github.playertwo1.promptlens.ui.components.LocalOpenHistory
import io.github.playertwo1.promptlens.ui.components.rememberSystemReduceMotion
import io.github.playertwo1.promptlens.ui.editor.ContextContent
import io.github.playertwo1.promptlens.ui.editor.ContextLens
import io.github.playertwo1.promptlens.ui.editor.LensScreenTitle
import io.github.playertwo1.promptlens.ui.editor.ModesContent
import io.github.playertwo1.promptlens.ui.editor.ResultContent
import io.github.playertwo1.promptlens.ui.editor.rememberPayloadPreview
import io.github.playertwo1.promptlens.ui.github.GitHubPanel
import io.github.playertwo1.promptlens.ui.keyboardFillsWindow
import io.github.playertwo1.promptlens.ui.library.libraryRoutes
import io.github.playertwo1.promptlens.ui.overlay.BUBBLE_ROUTE
import io.github.playertwo1.promptlens.ui.overlay.BubbleSettingsScreen
import io.github.playertwo1.promptlens.ui.project.ProjectSelectorSection
import io.github.playertwo1.promptlens.ui.project.ProjectSourcesContent
import io.github.playertwo1.promptlens.ui.project.SourcePreviewContent
import io.github.playertwo1.promptlens.ui.project.rememberSourcesBack
import io.github.playertwo1.promptlens.ui.screens.InicioScreen
import io.github.playertwo1.promptlens.ui.screens.RetentionScreen
import io.github.playertwo1.promptlens.ui.screens.SettingsScreen
import io.github.playertwo1.promptlens.ui.skills.LocalSkillHost
import io.github.playertwo1.promptlens.ui.skills.SkillHost
import io.github.playertwo1.promptlens.ui.swarm.LocalSwarmHost
import io.github.playertwo1.promptlens.ui.swarm.rememberSwarmHost
import io.github.playertwo1.promptlens.ui.swarm.swarmRoutes
import io.github.playertwo1.promptlens.ui.theme.LensBrand
import io.github.playertwo1.promptlens.ui.theme.LensTheme
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlin.math.abs
import kotlin.math.roundToInt

/** Fonte ampliada a partir da qual a barra vira menu de áreas (tela 61). */
private const val BIG_FONT_SCALE = 1.5f
private val MediumMinWidth = 600.dp
private val ExpandedMinWidth = 840.dp
private val RailWidth = 112.dp

private enum class LensLayout { Compact, Medium, Expanded }

/**
 * Casca do app: adaptação por largura útil, navegação por área com pilha própria e as telas.
 * [pendingRoute] vem de um Intent extra e é consumido uma única vez por [onRouteConsumed].
 */
@Composable
fun LensApp(
    graph: AppGraph,
    pendingRoute: String?,
    onRouteConsumed: () -> Unit,
) {
    val navController = rememberNavController()
    val reduceMotion = rememberSystemReduceMotion()
    val scope = rememberCoroutineScope()
    val shutter = remember(scope, reduceMotion) { LensShutterState(scope, reduceMotion) }
    val entry by navController.currentBackStackEntryAsState()
    val current = LensDestination.entries.firstOrNull { dest ->
        entry?.destination?.hierarchy?.any { it.route == dest.graphRoute } == true
    } ?: LensDestination.Inicio

    LaunchedEffect(pendingRoute) {
        val route = pendingRoute ?: return@LaunchedEffect
        // Numa abertura a frio o NavHost ainda não montou o grafo; navegar antes disso derruba o app.
        navController.currentBackStackEntryFlow.first()
        if (route == LensRoutes.BIBLIOTECA_SKILLS) openSkillCatalog(navController)
        resolvePendingRoute(route)?.let { target ->
            navigateToArea(navController, target.area)
            target.detailRoute?.let { detail ->
                navController.navigate(detail) { launchSingleTop = true }
            }
        }
        onRouteConsumed()
    }

    Box(modifier = Modifier.fillMaxSize()) {
        BoxWithConstraints(
            modifier = Modifier
                .fillMaxSize()
                .background(LensTheme.colors.background)
                // Insets de sistema e recortes, sem o teclado: a tela sobe com imePadding onde há campo.
                .windowInsetsPadding(WindowInsets.safeDrawing.exclude(WindowInsets.ime)),
        ) {
            val layout = when {
                maxWidth < MediumMinWidth -> LensLayout.Compact
                maxWidth < ExpandedMinWidth -> LensLayout.Medium
                else -> LensLayout.Expanded
            }
            val bigFont = LocalConfiguration.current.fontScale >= BIG_FONT_SCALE
            val select: (LensDestination) -> Unit = { navigateToArea(navController, it) }
            var areaBarHeight by remember { mutableIntStateOf(0) }
            // O teclado cobre a barra de áreas: sem descontar a altura dela, o imePadding das telas deixaria uma faixa vazia.
            val underKeyboard = if (layout == LensLayout.Compact) {
                WindowInsets.safeDrawing.exclude(WindowInsets.ime).add(WindowInsets(bottom = areaBarHeight))
            } else {
                WindowInsets(0)
            }

            Row(modifier = Modifier.fillMaxSize()) {
                if (layout != LensLayout.Compact) {
                    LensRail(current = current, onSelect = select)
                }
                Column(modifier = Modifier.weight(1f).fillMaxHeight()) {
                    val skillHost = remember(graph, navController) {
                        SkillHost(
                            skills = graph.skills,
                            openCatalog = { openSkillCatalog(navController) },
                            useInEditor = { text ->
                                graph.editor.replaceText(text)
                                navigateToArea(navController, LensDestination.Inicio)
                                navController.popBackStack(LensDestination.Inicio.id, inclusive = false)
                            },
                            saveToLibrary = { title, text -> graph.library.savePrompt(null, title, text) != null },
                        )
                    }
                    val swarmHost = rememberSwarmHost(graph, navController)
                    CompositionLocalProvider(
                        LocalOpenHistory provides { openHistory(navController) },
                        LocalSkillHost provides skillHost,
                        LocalSwarmHost provides swarmHost,
                    ) {
                        LensNavHost(
                            navController = navController,
                            graph = graph,
                            expanded = layout == LensLayout.Expanded,
                            reduceMotion = reduceMotion,
                            shutter = shutter,
                            onSelectArea = select,
                            modifier = Modifier.weight(1f).consumeWindowInsets(underKeyboard),
                        )
                    }
                    if (layout == LensLayout.Compact) {
                        Box(Modifier.onSizeChanged { areaBarHeight = it.height }) {
                            if (bigFont) {
                                LensAreaMenu(current = current, onSelect = select)
                            } else {
                                LensBottomBar(current = current, onSelect = select)
                            }
                        }
                    }
                }
            }
        }
        LensShutter(shutter)
    }
}

@Composable
private fun LensNavHost(
    navController: NavHostController,
    graph: AppGraph,
    expanded: Boolean,
    reduceMotion: Boolean,
    shutter: LensShutterState,
    onSelectArea: (LensDestination) -> Unit,
    modifier: Modifier = Modifier,
) {
    val editor = graph.editor
    val openSettings = { onSelectArea(LensDestination.Configuracoes) }
    val onSentToAgent: (String) -> Unit = { id -> navController.navigate(LensRoutes.conversaRoute(id)) }
    NavHost(
        navController = navController,
        startDestination = LensDestination.Inicio.graphRoute,
        modifier = modifier,
        enterTransition = { if (reduceMotion) EnterTransition.None else fadeIn(tween(220)) + scaleIn(tween(260), initialScale = 1.04f) },
        exitTransition = { if (reduceMotion) ExitTransition.None else fadeOut(tween(160)) },
        popEnterTransition = { if (reduceMotion) EnterTransition.None else fadeIn(tween(220)) + scaleIn(tween(260), initialScale = 1.04f) },
        popExitTransition = { if (reduceMotion) ExitTransition.None else fadeOut(tween(160)) },
    ) {
        navigation(startDestination = LensDestination.Inicio.id, route = LensDestination.Inicio.graphRoute) {
            composable(LensDestination.Inicio.id) {
                val projects by graph.projects.state.collectAsStateWithLifecycle()
                InicioScreen(
                    session = editor,
                    expanded = expanded,
                    onOpenSettings = openSettings,
                    onOpenContext = { navController.navigate(LensRoutes.CONTEXT) },
                    onOpenModes = { navController.navigate(LensRoutes.MODES) },
                    onOpenResult = { navController.navigate(LensRoutes.RESULT) },
                    onOpenAccounts = { openAccounts(navController) },
                    onOpenProjects = { onSelectArea(LensDestination.Projetos) },
                    onOpenBalloon = {
                        // Primeiro acesso: a tela Balão de Configurações, com a área Configurações na barra.
                        navigateToArea(navController, LensDestination.Configuracoes)
                        navController.navigate(BUBBLE_ROUTE)
                    },
                    agents = graph.agents,
                    onSentToAgent = onSentToAgent,
                    projectName = projects.activeProject?.name,
                    revealResult = shutter::cross,
                    welcome = remember { !graph.settings.welcomed },
                    onWelcomed = graph.settings::markWelcomed,
                )
            }
            composable(LensRoutes.RESULT) {
                DetailFrame(
                    title = stringResource(R.string.editor_title_short),
                    onBack = {
                        editor.dismissResult()
                        navController.popBackStack()
                    },
                    onOpenSettings = openSettings,
                ) {
                    val state by editor.state.collectAsStateWithLifecycle()
                    val hasResult = state.operation is ImproveState.Done ||
                        (state.operation as? ImproveState.Running)?.previousResult != null
                    if (hasResult) {
                        ResultContent(
                            session = editor,
                            onAccepted = { navController.popBackStack() },
                            onShared = { navController.popBackStack() },
                            agents = graph.agents,
                            onSentToAgent = onSentToAgent,
                        )
                    } else {
                        LensEmptyState(
                            icon = R.drawable.ic_spark,
                            title = stringResource(R.string.result_empty_title),
                            body = stringResource(R.string.result_route_empty_body),
                        )
                    }
                }
            }
            composable(LensRoutes.CONTEXT) {
                DetailFrame(
                    title = stringResource(R.string.editor_title_short),
                    onBack = { navController.popBackStack() },
                    onOpenSettings = openSettings,
                ) {
                    ContextContent(session = editor, onApply = { navController.popBackStack() })
                }
            }
            composable(LensRoutes.MODES) {
                DetailFrame(
                    title = stringResource(R.string.editor_title_short),
                    onBack = { navController.popBackStack() },
                    onOpenSettings = openSettings,
                ) {
                    ModesContent(session = editor)
                }
            }
        }
        navigation(startDestination = LensDestination.Agentes.id, route = LensDestination.Agentes.graphRoute) {
            composable(LensDestination.Agentes.id) {
                AreaFrame(onOpenSettings = openSettings) {
                    AgentesContent(
                        useCases = graph.agents,
                        onOpenConversation = { id -> navController.navigate(LensRoutes.conversaRoute(id)) },
                        onOpenAccounts = { openAccounts(navController) },
                    )
                }
            }
            composable(
                LensRoutes.CONVERSA,
                arguments = listOf(navArgument("id") { type = NavType.StringType }),
            ) { entry ->
                ConversaFrame(
                    title = stringResource(R.string.area_agentes),
                    onBack = { navController.popBackStack() },
                    onOpenSettings = openSettings,
                ) {
                    ConversaContent(
                        useCases = graph.agents,
                        sessionId = entry.arguments?.getString("id").orEmpty(),
                        onOpenAccounts = { openAccounts(navController) },
                        onClosed = { navController.popBackStack() },
                    )
                }
            }
            swarmRoutes(
                navController = navController,
                graph = graph,
                onOpenSettings = openSettings,
                onOpenEditor = {
                    navigateToArea(navController, LensDestination.Inicio)
                    navController.popBackStack(LensDestination.Inicio.id, inclusive = false)
                },
            )
        }
        navigation(startDestination = LensDestination.Projetos.id, route = LensDestination.Projetos.graphRoute) {
            composable(LensDestination.Projetos.id) {
                val projectState by graph.projects.state.collectAsStateWithLifecycle()
                val treeLauncher = rememberLauncherForActivityResult(
                    contract = ActivityResultContracts.OpenDocumentTree(),
                ) { uri ->
                    if (uri != null) {
                        graph.projects.openProject(uri)
                    }
                }
                LifecycleEventEffect(Lifecycle.Event.ON_RESUME) {
                    graph.projects.verifyAccessOnResume()
                }
                AreaFrame(onOpenSettings = openSettings) {
                    ProjetosContent(
                        state = projectState,
                        onOpenFolder = { treeLauncher.launch(null) },
                        onSelectNone = { graph.projects.clearActiveProject() },
                        onSelectRecent = { graph.projects.selectRecentProject(it) },
                        onForgetProject = {
                            graph.sources.forgetProject(it)
                            graph.projects.forgetProject(it)
                        },
                        onCreateProject = { graph.projects.createProject(it) },
                        onOpenSources = { navController.navigate(LensRoutes.projectSourcesRoute(it)) { launchSingleTop = true } },
                        onOpenGitHub = { openGitHub(navController) },
                        editor = editor,
                    )
                }
            }
            composable(LensRoutes.PROJETO_FONTES) { entry ->
                val projectId = entry.arguments?.getString("project").orEmpty()
                val projectState by graph.projects.state.collectAsStateWithLifecycle()
                val back = rememberSourcesBack(graph.sources, graph.githubLinker, onLeave = { navController.popBackStack() })
                DetailFrame(title = stringResource(R.string.area_projetos), onBack = back, onOpenSettings = openSettings) {
                    ProjectSourcesContent(
                        sources = graph.sources,
                        gitHub = graph.githubLinker,
                        project = projectState.recentProjects.firstOrNull { it.id == projectId },
                        projectId = projectId,
                        onOpenSource = { navController.navigate(LensRoutes.projectSourceRoute(projectId, it)) { launchSingleTop = true } },
                    )
                }
            }
            composable(LensRoutes.PROJETO_FONTE) { entry ->
                val projectId = entry.arguments?.getString("project").orEmpty()
                ConversaFrame(
                    title = stringResource(R.string.area_projetos),
                    onBack = { navController.popBackStack() },
                    onOpenSettings = openSettings,
                ) {
                    SourcePreviewContent(
                        sources = graph.sources,
                        gitHub = graph.githubLinker,
                        sessions = graph.sessions,
                        editor = graph.editor,
                        projectId = projectId,
                        sourceId = entry.arguments?.getString("source").orEmpty(),
                        onUsed = { conversationId ->
                            if (conversationId == null) {
                                onSelectArea(LensDestination.Inicio)
                            } else {
                                openHistory(navController)
                                navController.navigate(LensRoutes.conversaRoute(conversationId)) { launchSingleTop = true }
                            }
                        },
                        onClosed = { navController.popBackStack() },
                    )
                }
            }
        }
        navigation(startDestination = LensDestination.Biblioteca.id, route = LensDestination.Biblioteca.graphRoute) {
            libraryRoutes(
                navController = navController,
                graph = graph,
                onOpenSettings = openSettings,
                onOpenEditor = { onSelectArea(LensDestination.Inicio) },
                onOpenConversation = { id ->
                    openHistory(navController)
                    navController.navigate(LensRoutes.conversaRoute(id)) { launchSingleTop = true }
                },
                onOpenAccounts = { openAccounts(navController) },
            )
        }
        navigation(startDestination = LensDestination.Configuracoes.id, route = LensDestination.Configuracoes.graphRoute) {
            composable(LensDestination.Configuracoes.id) {
                val githubAccountState by graph.githubController.accountState.collectAsStateWithLifecycle()
                AreaFrame(onOpenSettings = openSettings) {
                    SettingsScreen(
                        onOpenRetention = { navController.navigate(LensRoutes.RETENTION) },
                        onOpenBubble = { navController.navigate(BUBBLE_ROUTE) },
                        settings = graph.settings,
                        agents = graph.agents,
                        onOpenAccounts = { navController.navigate(LensRoutes.CONTAS) },
                        onOpenGitHub = { navController.navigate(LensRoutes.GITHUB) },
                        githubAccountState = githubAccountState,
                    )
                }
            }
            composable(LensRoutes.GITHUB) {
                val githubController = graph.githubController
                val accountState by githubController.accountState.collectAsStateWithLifecycle()
                val workspaceState by githubController.workspaceState.collectAsStateWithLifecycle()
                val customClientId by githubController.customOAuthClientId.collectAsStateWithLifecycle()
                val deviceFlowEnabled = customClientId.isNotEmpty() || githubController.isDeviceFlowConfigured
                DetailFrame(
                    title = stringResource(R.string.area_configuracoes),
                    onBack = { navController.popBackStack() },
                    onOpenSettings = openSettings,
                ) {
                    LensScreenTitle(text = stringResource(R.string.github_title))
                    GitHubPanel(
                        accountState = accountState,
                        workspaceState = workspaceState,
                        deviceFlowEnabled = deviceFlowEnabled,
                        onStartDeviceFlow = { githubController.startDeviceFlow() },
                        onCancelDeviceFlow = { githubController.cancelDeviceFlow() },
                        onConnectToken = { token -> githubController.connectWithPersonalToken(token) },
                        onDisconnect = { githubController.disconnect() },
                        onRefreshRepos = { githubController.refreshRepositories() },
                        onSelectRepo = { repoSummary -> githubController.selectRepository(repoSummary) },
                        onApproveAndPublish = { pushHash, prTitle, prBody, prBase ->
                            githubController.approveAndPublishProposal(
                                approvedPushHash = pushHash,
                                createPrTitle = prTitle,
                                createPrBody = prBody,
                                createPrBaseBranch = prBase,
                            )
                        },
                        onCancelProposal = { githubController.cancelProposal() },
                        customOAuthClientId = customClientId,
                        onSaveOAuthClientId = { clientId -> githubController.saveCustomOAuthClientId(clientId) },
                        onClearOAuthClientId = { githubController.clearCustomOAuthClientId() },
                    )
                }
            }
            composable(LensRoutes.CONTAS) {
                DetailFrame(
                    title = stringResource(R.string.area_configuracoes),
                    onBack = { navController.popBackStack() },
                    onOpenSettings = openSettings,
                ) {
                    LensScreenTitle(text = stringResource(R.string.contas_title))
                    ContasContent(
                        useCases = graph.agents,
                        login = graph.login,
                        unavailable = ProviderRegistry.unavailable,
                        onOpenCatalog = { ref ->
                            val isCatalogCapable = graph.agents.adapters.any {
                                it.providerId == ref.providerId && it is CatalogCapableAdapter
                            }
                            if (isCatalogCapable) {
                                navController.navigate(LensRoutes.catalogRoute(ref.providerId, ref.accountId)) {
                                    launchSingleTop = true
                                }
                            }
                        },
                    )
                }
            }
            composable(LensRoutes.CONTAS_CATALOG) { entry ->
                DetailFrame(
                    title = stringResource(R.string.contas_title),
                    onBack = { navController.popBackStack() },
                    onOpenSettings = openSettings,
                ) {
                    ProviderCatalogContent(
                        useCases = graph.agents,
                        providerId = entry.arguments?.getString("provider").orEmpty(),
                        accountId = entry.arguments?.getString("account").orEmpty(),
                        onOpenAccounts = { navController.popBackStack() },
                        onOpenConversation = { id ->
                            openHistory(navController)
                            navController.navigate(LensRoutes.conversaRoute(id)) { launchSingleTop = true }
                        },
                    )
                }
            }
            composable(LensRoutes.RETENTION) {
                DetailFrame(
                    title = stringResource(R.string.area_configuracoes),
                    onBack = { navController.popBackStack() },
                    onOpenSettings = openSettings,
                ) {
                    RetentionScreen(settings = graph.settings, agents = graph.agents, swarm = graph.swarm)
                }
            }
            composable(BUBBLE_ROUTE) {
                DetailFrame(
                    title = stringResource(R.string.area_configuracoes),
                    onBack = { navController.popBackStack() },
                    onOpenSettings = openSettings,
                ) {
                    BubbleSettingsScreen(
                        session = editor,
                        onBack = { navController.popBackStack() },
                    )
                }
            }
        }
    }
}

/** Abre a lista de conversas, mesmo que a área Agentes tenha parado dentro de uma delas. */
private fun openHistory(navController: NavHostController) {
    navigateToArea(navController, LensDestination.Agentes)
    navController.popBackStack(LensDestination.Agentes.id, inclusive = false)
}

/** Abre o catálogo de skills na Biblioteca. */
private fun openSkillCatalog(navController: NavHostController) {
    navigateToArea(navController, LensDestination.Biblioteca)
    navController.popBackStack(LensDestination.Biblioteca.id, inclusive = false)
    navController.navigate(LensRoutes.BIBLIOTECA_SKILLS) { launchSingleTop = true }
}

/** Abre Contas e modelos, dentro de Configurações, com a pilha de Configurações. */
private fun openAccounts(navController: NavHostController) {
    navigateToArea(navController, LensDestination.Configuracoes)
    navController.navigate(LensRoutes.CONTAS) { launchSingleTop = true }
}

/** Abre a integração GitHub, dentro de Configurações, com a pilha de Configurações. */
private fun openGitHub(navController: NavHostController) {
    navigateToArea(navController, LensDestination.Configuracoes)
    navController.navigate(LensRoutes.GITHUB) { launchSingleTop = true }
}

/**
 * Moldura da conversa: a lista rola sozinha e o campo sobe com o teclado. Não usa rolagem externa,
 * porque uma lista dentro de rolagem vertical recebe altura infinita.
 */
@Composable
internal fun ConversaFrame(
    title: String,
    onBack: () -> Unit,
    onOpenSettings: () -> Unit,
    content: @Composable () -> Unit,
) {
    Column(modifier = Modifier.fillMaxSize()) {
        // Celular deitado com o teclado aberto: a altura que sobra fica para o campo e o envio.
        if (!keyboardFillsWindow()) LensSubHeader(title = title, onBack = onBack, onOpenSettings = onOpenSettings)
        Column(
            modifier = Modifier
                .weight(1f)
                .fillMaxWidth()
                .imePadding()
                .padding(start = 20.dp, end = 20.dp, bottom = 14.dp),
        ) {
            content()
        }
    }
}

/**
 * Tela de área raiz: cabeçalho da marca acima do conteúdo da área.
 * Cada tela raiz gerencia sua própria rolagem (por exemplo, `verticalScroll` e `imePadding`) e margem.
 */
@Composable
internal fun AreaFrame(onOpenSettings: () -> Unit, content: @Composable () -> Unit) {
    Column(modifier = Modifier.fillMaxSize()) {
        LensBrandHeader(onOpenSettings = onOpenSettings)
        content()
    }
}

/** Área Projetos: título da área e seletor de projeto em contêiner rolável com margem padrão. */
@Composable
internal fun ProjetosContent(
    state: ProjectRepositoryState,
    onOpenFolder: () -> Unit,
    onSelectNone: () -> Unit,
    onSelectRecent: (String) -> Unit,
    onForgetProject: (String) -> Unit,
    modifier: Modifier = Modifier,
    onCreateProject: ((String) -> Unit)? = null,
    onOpenSources: ((String) -> Unit)? = null,
    onOpenGitHub: (() -> Unit)? = null,
    editor: EditorSession? = null,
) {
    Column(
        modifier = modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .imePadding()
            .padding(start = 20.dp, end = 20.dp, bottom = 14.dp),
    ) {
        LensScreenTitle(text = stringResource(R.string.area_projetos))
        // Com projeto aberto, o ajuste do contexto é o que a pessoa vem fazer; sem projeto, é escolher um.
        val lensFirst = state.activeProject != null
        if (editor != null && lensFirst) ContextLens(editor, rememberPayloadPreview(editor), Modifier.padding(bottom = 14.dp))
        ProjectSelectorSection(
            state = state,
            onOpenFolder = onOpenFolder,
            onSelectNone = onSelectNone,
            onSelectRecent = onSelectRecent,
            onForgetProject = onForgetProject,
            onCreateProject = onCreateProject,
            onOpenSources = onOpenSources,
        )
        if (editor != null && !lensFirst) ContextLens(editor, rememberPayloadPreview(editor), Modifier.padding(top = 24.dp))
        if (onOpenGitHub != null) {
            LensSectionTitle(text = stringResource(R.string.github_title))
            LensListRow(
                headline = stringResource(R.string.github_projects_entry),
                supporting = stringResource(R.string.github_projects_entry_supporting),
                leading = { LensTile(icon = R.drawable.ic_nav_folder) },
                trailing = {
                    Icon(
                        painter = painterResource(R.drawable.ic_arrow_right),
                        contentDescription = null,
                        tint = LensTheme.colors.textSecondary,
                        modifier = Modifier.height(16.dp),
                    )
                },
                onClick = onOpenGitHub,
                horizontalPadding = 0.dp,
            )
        }
    }
}

/** Tela empilhada: voltar e nome da área no topo; o conteúdo rola e sobe com o teclado. */
@Composable
internal fun DetailFrame(
    title: String,
    onBack: () -> Unit,
    onOpenSettings: () -> Unit,
    content: @Composable ColumnScope.() -> Unit,
) {
    Column(modifier = Modifier.fillMaxSize()) {
        LensSubHeader(title = title, onBack = onBack, onOpenSettings = onOpenSettings)
        Column(
            modifier = Modifier
                .weight(1f)
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .imePadding()
                .padding(start = 20.dp, end = 20.dp, bottom = 14.dp),
            content = content,
        )
    }
}

@Composable
private fun LensRail(current: LensDestination, onSelect: (LensDestination) -> Unit) {
    val colors = LensTheme.colors
    Column(
        modifier = Modifier
            .width(RailWidth)
            .fillMaxHeight()
            .background(colors.navigation)
            .padding(top = 24.dp, bottom = 12.dp),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        LensDestination.entries.forEach { dest ->
            val selected = dest == current
            val label = stringResource(dest.labelRes)
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .defaultMinSize(minHeight = 72.dp)
                    .selectable(selected = selected, role = Role.Tab, onClick = { onSelect(dest) })
                    .semantics(mergeDescendants = true) {}
                    .padding(vertical = 8.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.Center,
            ) {
                AreaPill(dest = dest, selected = selected)
                Spacer(Modifier.height(4.dp))
                Text(
                    text = label,
                    fontSize = 12.sp,
                    fontWeight = if (selected) FontWeight.Bold else FontWeight.SemiBold,
                    color = if (selected) colors.accent else colors.textSecondary,
                    maxLines = 1,
                )
            }
        }
    }
}

/** Barra de áreas: o indicador laranja desliza até a área escolhida e estica enquanto anda. */
@Composable
private fun LensBottomBar(current: LensDestination, onSelect: (LensDestination) -> Unit) {
    val colors = LensTheme.colors
    val reduceMotion = rememberSystemReduceMotion()
    val position = remember { Animatable(current.ordinal.toFloat()) }
    LaunchedEffect(current) { position.animateTo(current.ordinal.toFloat(), LensMotion.tabSpec(reduceMotion)) }
    BoxWithConstraints(
        modifier = Modifier
            .fillMaxWidth()
            .padding(horizontal = 8.dp, vertical = 6.dp)
            .background(colors.surface, CircleShape)
            .border(width = 1.dp, color = colors.divider, shape = CircleShape)
            .padding(4.dp),
    ) {
        val tab = maxWidth / LensDestination.entries.size
        Box(
            modifier = Modifier
                .offset { IntOffset((position.value * tab.toPx()).roundToInt(), 0) }
                .size(width = tab, height = 56.dp)
                .graphicsLayer {
                    val stretch = (abs(position.velocity) / 40f).coerceAtMost(0.35f)
                    scaleX = 1f + stretch
                    scaleY = 1f - stretch / 2
                }
                .background(LensBrand.Orange, CircleShape),
        )
        Row(verticalAlignment = Alignment.CenterVertically) {
            LensDestination.entries.forEach { dest ->
                val selected = dest == current
                // A cor acompanha o indicador, não a seleção: o rótulo só escurece quando o laranja chega nele.
                val covered by remember(dest) { derivedStateOf { abs(position.value - dest.ordinal) < 0.5f } }
                val tint = if (covered) LensBrand.Ink else colors.textSecondary
                Column(
                    modifier = Modifier
                        .weight(1f)
                        .height(56.dp)
                        .clip(CircleShape)
                        .selectable(selected = selected, role = Role.Tab, onClick = { onSelect(dest) })
                        .semantics(mergeDescendants = true) {},
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.Center,
                ) {
                    Icon(painter = painterResource(dest.iconRes), contentDescription = null, tint = tint, modifier = Modifier.size(22.dp))
                    Text(
                        text = stringResource(dest.shortLabelRes()),
                        fontSize = 12.sp,
                        fontWeight = if (selected) FontWeight.Bold else FontWeight.SemiBold,
                        color = tint,
                        maxLines = 1,
                        softWrap = false,
                    )
                }
            }
        }
    }
}

/** Com fonte ampliada, os rótulos não cabem em cinco colunas: o menu lista as áreas por extenso. */
@Composable
private fun LensAreaMenu(current: LensDestination, onSelect: (LensDestination) -> Unit) {
    val colors = LensTheme.colors
    var expanded by remember { mutableStateOf(false) }
    Box(
        modifier = Modifier
            .fillMaxWidth()
            .background(colors.navigation)
            .border(width = 1.dp, color = colors.divider),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .defaultMinSize(minHeight = 64.dp)
                .clickable(role = Role.Button, onClick = { expanded = true })
                .padding(horizontal = 20.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = stringResource(current.labelRes),
                style = LensTheme.type.action,
                color = colors.text,
                modifier = Modifier.weight(1f),
            )
            Icon(
                painter = painterResource(R.drawable.ic_arrow_right),
                contentDescription = stringResource(R.string.area_menu_cd),
                tint = colors.textSecondary,
                modifier = Modifier.size(18.dp),
            )
        }
        DropdownMenu(expanded = expanded, onDismissRequest = { expanded = false }) {
            LensDestination.entries.forEach { dest ->
                DropdownMenuItem(
                    text = { Text(text = stringResource(dest.labelRes), style = LensTheme.type.action) },
                    leadingIcon = {
                        Icon(
                            painter = painterResource(dest.iconRes),
                            contentDescription = null,
                            tint = if (dest == current) colors.accent else colors.textSecondary,
                        )
                    },
                    onClick = {
                        expanded = false
                        onSelect(dest)
                    },
                    modifier = Modifier.semantics { selected = dest == current },
                )
            }
        }
    }
}

@Composable
private fun AreaPill(dest: LensDestination, selected: Boolean) {
    val colors = LensTheme.colors
    Box(
        modifier = Modifier
            .clip(RoundedCornerShape(20.dp))
            .background(if (selected) colors.accent.copy(alpha = 0.14f) else androidx.compose.ui.graphics.Color.Transparent)
            .padding(horizontal = 15.dp, vertical = 4.dp),
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            painter = painterResource(dest.iconRes),
            contentDescription = null,
            tint = if (selected) colors.accent else colors.textSecondary,
            modifier = Modifier.size(22.dp),
        )
    }
}

/** Rótulo curto da barra inferior (Ajustes), mesmo nome que a tela de Configurações usa no título. */
private fun LensDestination.shortLabelRes(): Int = when (this) {
    LensDestination.Configuracoes -> R.string.area_configuracoes_short
    else -> labelRes
}

/** Destino resolvido para uma rota recebida por Intent extra ([LensDestination.EXTRA_ROUTE]). */
internal data class PendingRouteTarget(
    val area: LensDestination,
    val detailRoute: String? = null,
)

/** Mapeia rotas internas do balão e deep links para a área base e tela empilhada opcional. */
internal fun resolvePendingRoute(route: String): PendingRouteTarget? = when {
    // "Expandir" do balão com resultado: a mesma tela de resultado do app, sobre a área Início.
    route == LensRoutes.RESULT -> PendingRouteTarget(LensDestination.Inicio, LensRoutes.RESULT)
    // "Modos" do balão: abre a tela de modos sobre a área Início.
    route == LensRoutes.MODES -> PendingRouteTarget(LensDestination.Inicio, LensRoutes.MODES)
    // "Expandir" do balão na aba Agente: abre a conversa certa (sessão do processo).
    route.startsWith(LensRoutes.CONVERSA_PREFIX) -> PendingRouteTarget(LensDestination.Agentes, route)
    route == LensRoutes.CONTAS -> PendingRouteTarget(LensDestination.Configuracoes, LensRoutes.CONTAS)
    route == LensRoutes.GITHUB -> PendingRouteTarget(LensDestination.Configuracoes, LensRoutes.GITHUB)
    else -> LensDestination.fromId(route)?.let { PendingRouteTarget(it) }
}

/** Navegação entre áreas: cada uma guarda sua pilha ao sair e a restaura ao voltar. */
internal fun navigateToArea(navController: NavHostController, destination: LensDestination) {
    navController.navigate(destination.graphRoute) {
        popUpTo(navController.graph.findStartDestination().id) { saveState = true }
        launchSingleTop = true
        restoreState = true
    }
}
