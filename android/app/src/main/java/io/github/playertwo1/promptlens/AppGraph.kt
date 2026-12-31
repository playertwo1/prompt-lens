package io.github.playertwo1.promptlens

import android.content.Context
import io.github.playertwo1.promptlens.agent.AgentAdapter
import io.github.playertwo1.promptlens.agent.AgentImprover
import io.github.playertwo1.promptlens.agent.AgentPreferences
import io.github.playertwo1.promptlens.agent.AgentUseCases
import io.github.playertwo1.promptlens.agent.AttachmentImportCoordinator
import io.github.playertwo1.promptlens.agent.BackgroundGeneration
import io.github.playertwo1.promptlens.agent.LoginCoordinator
import io.github.playertwo1.promptlens.agent.LoginFlow
import io.github.playertwo1.promptlens.agent.ProviderRegistry
import io.github.playertwo1.promptlens.agent.SessionStore
import io.github.playertwo1.promptlens.agent.WorkKeepAlive
import io.github.playertwo1.promptlens.agent.autonomy.AutonomyDefaults
import io.github.playertwo1.promptlens.agent.autonomy.EffectExecutor
import io.github.playertwo1.promptlens.agent.autonomy.SharedPreferencesStore
import io.github.playertwo1.promptlens.agent.history.SessionHistory
import io.github.playertwo1.promptlens.agent.history.SqliteSessionRepository
import io.github.playertwo1.promptlens.agent.keepAliveWhileBusy
import io.github.playertwo1.promptlens.agent.simulatedEffectExecutor
import io.github.playertwo1.promptlens.agent.workKeepAliveService
import io.github.playertwo1.promptlens.core.StarterLanguage
import io.github.playertwo1.promptlens.core.redactSecretsDetailed
import io.github.playertwo1.promptlens.editor.AttachmentReader
import io.github.playertwo1.promptlens.editor.ContentResolverAttachmentSource
import io.github.playertwo1.promptlens.editor.EditorSession
import io.github.playertwo1.promptlens.editor.FailureReason
import io.github.playertwo1.promptlens.editor.ImproveState
import io.github.playertwo1.promptlens.editor.PayloadBuilder
import io.github.playertwo1.promptlens.github.GitHubAccountStore
import io.github.playertwo1.promptlens.github.GitHubController
import io.github.playertwo1.promptlens.github.GitHubProjectCache
import io.github.playertwo1.promptlens.github.GitHubRepository
import io.github.playertwo1.promptlens.github.KeystoreGitHubTokenStorage
import io.github.playertwo1.promptlens.github.OkHttpGitHubApiClient
import io.github.playertwo1.promptlens.github.PrefsGitHubOAuthClientIdStore
import io.github.playertwo1.promptlens.library.AndroidLibraryFile
import io.github.playertwo1.promptlens.library.LibraryRepository
import io.github.playertwo1.promptlens.library.LibraryStore
import io.github.playertwo1.promptlens.project.ProjectRepository
import io.github.playertwo1.promptlens.settings.SettingsStore
import io.github.playertwo1.promptlens.skills.OriginProject
import io.github.playertwo1.promptlens.skills.SkillCatalog
import io.github.playertwo1.promptlens.skills.SkillDynamicPromptBuilder
import io.github.playertwo1.promptlens.skills.SkillEnhanceResult
import io.github.playertwo1.promptlens.skills.SkillPromptEnhancer
import io.github.playertwo1.promptlens.skills.SkillRuntime
import io.github.playertwo1.promptlens.skills.SkillSectionStore
import io.github.playertwo1.promptlens.skills.SkillSessions
import io.github.playertwo1.promptlens.sources.DriveAuthorizer
import io.github.playertwo1.promptlens.sources.DriveClient
import io.github.playertwo1.promptlens.sources.GitHubAccess
import io.github.playertwo1.promptlens.sources.GitHubLinker
import io.github.playertwo1.promptlens.sources.GitHubSourceClient
import io.github.playertwo1.promptlens.sources.GoogleDriveAuthorizer
import io.github.playertwo1.promptlens.sources.KeystoreDriveAccounts
import io.github.playertwo1.promptlens.sources.KeystoreGitHubSourceAccounts
import io.github.playertwo1.promptlens.sources.KeystoreSourceCipher
import io.github.playertwo1.promptlens.sources.ProjectSources
import io.github.playertwo1.promptlens.sources.SourceAttachmentId
import io.github.playertwo1.promptlens.sources.SourceCache
import io.github.playertwo1.promptlens.sources.SourceCheck
import io.github.playertwo1.promptlens.sources.SourceGate
import io.github.playertwo1.promptlens.sources.SourceStore
import io.github.playertwo1.promptlens.swarm.SwarmEnhanceResult
import io.github.playertwo1.promptlens.swarm.SwarmHub
import io.github.playertwo1.promptlens.swarm.SwarmPromptDraftStore
import io.github.playertwo1.promptlens.swarm.SwarmRunStore
import io.github.playertwo1.promptlens.ui.skills.SkillGeneratorMemory
import io.github.playertwo1.promptlens.ui.swarm.SwarmPlans
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import okhttp3.OkHttpClient
import java.io.File

/**
 * Grafo de dependências manual. Editor, biblioteca e sessões vivem enquanto o processo viver, então
 * rotação e recriação da Activity não repetem uma melhoria nem uma resposta em andamento.
 * [adapters] é injetável em teste; o registro real fica em [ProviderRegistry].
 */
class AppGraph(
    context: Context,
    val adapters: List<AgentAdapter> = ProviderRegistry.adapters(context),
    appScope: CoroutineScope = CoroutineScope(SupervisorJob() + Dispatchers.Default),
    driveAuthorizer: (Context) -> DriveAuthorizer = ::GoogleDriveAuthorizer,
    keepAlive: WorkKeepAlive = workKeepAliveService(context),
) {
    val settings: SettingsStore = SettingsStore(context)
    val projects: ProjectRepository = ProjectRepository(context, scope = appScope)
    private val sharedHttpClient: OkHttpClient by lazy { OkHttpClient() }
    val github: GitHubRepository by lazy {
        GitHubRepository(
            accountStore = GitHubAccountStore(KeystoreGitHubTokenStorage(context)),
            api = OkHttpGitHubApiClient(client = sharedHttpClient),
            cache = GitHubProjectCache(File(context.filesDir, "github_cache")),
            oauthClientId = BuildConfig.GITHUB_OAUTH_CLIENT_ID,
            oauthClientIdStore = PrefsGitHubOAuthClientIdStore(context),
        )
    }

    /** Controlador GitHub no escopo do processo: OAuth Device Flow sobrevive a rotação e troca de app. */
    val githubController: GitHubController by lazy { GitHubController(github, appScope) }
    val library: LibraryRepository = LibraryRepository(
        store = LibraryStore(AndroidLibraryFile(File(context.filesDir, AndroidLibraryFile.FILE_NAME))),
        scope = appScope,
        starterLanguage = {
            if (context.resources.configuration.locales[0].language == "pt") StarterLanguage.PT_BR else StarterLanguage.EN
        },
    )
    val agentPreferences: AgentPreferences = AgentPreferences(context)

    /** Modo de autonomia padrão por conta e projeto. Só vale para sessões novas. */
    val autonomyDefaults: AutonomyDefaults = AutonomyDefaults(SharedPreferencesStore(context))

    /** Quem produz efeitos: simulado em debug, "sem ferramentas" no release. Não há ferramentas reais nesta versão. */
    val effectExecutor: EffectExecutor = simulatedEffectExecutor()
    val skillCatalog: SkillCatalog = SkillCatalog(
        AndroidLibraryFile(File(context.filesDir, SkillCatalog.FILE_NAME)),
        mask = { redactSecretsDetailed(it).text },
    )
    val skillSections: SkillSectionStore = SkillSectionStore(
        AndroidLibraryFile(File(context.filesDir, SkillSectionStore.FILE_NAME)),
        mask = { redactSecretsDetailed(it).text },
    )
    private val skillRuntime = SkillRuntime(
        catalog = skillCatalog,
        mask = { redactSecretsDetailed(it).text },
        rules = { library.state.value.rules },
        sections = skillSections,
    )
    private val githubAccess by lazy {
        GitHubAccess({ github }, KeystoreGitHubSourceAccounts(context.noBackupFilesDir)) { token ->
            GitHubSourceClient(token, client = sharedHttpClient)
        }
    }
    val githubLinker: GitHubLinker by lazy { GitHubLinker(appScope, githubAccess, sources) }

    /** Fontes remotas dos projetos. Criadas no primeiro uso; o portão de envio passa por elas. */
    val sources: ProjectSources by lazy {
        val dir = File(context.noBackupFilesDir, "sources")
        ProjectSources(
            scope = appScope,
            store = SourceStore(File(dir, "sources.json")),
            cache = SourceCache(File(dir, "cache"), KeystoreSourceCipher()),
            accounts = KeystoreDriveAccounts(context.noBackupFilesDir),
            authorizer = driveAuthorizer(context),
            driveClient = { token -> DriveClient(token, client = sharedHttpClient) },
            github = githubAccess,
            onBlocked = { ids ->
                sessions.dropSources(ids)
                editor.dropSources(ids)
                swarm.dropSources(ids)
                swarmGeneration.cancelAll()
                swarmPlans.clear()
            },
        )
    }
    private val sourceGate = SourceGate { ids -> if (ids.any(SourceAttachmentId::isSourceAttachment)) sources.check(ids) else SourceCheck.Ok }
    val sessions: SessionStore = SessionStore(
        scope = appScope,
        adapters = adapters,
        pausedAccounts = agentPreferences.paused,
        defaultMode = { account, projectId -> autonomyDefaults.defaultFor(account, projectId) },
        effectExecutor = effectExecutor,
        history = SessionHistory(
            repository = SqliteSessionRepository(File(context.noBackupFilesDir, SqliteSessionRepository.FILE_NAME)),
            scope = appScope,
            mask = { redactSecretsDetailed(it).text },
        ),
        skills = skillRuntime,
        sourceGate = sourceGate,
    )
    val skills: SkillSessions = SkillSessions(sessions, skillCatalog, skillSections)

    /** Fachada estática do enxame: histórico congelado em leitura, rascunho do criador e variantes de rotina. */
    val swarm: SwarmHub = SwarmHub(
        scope = appScope,
        store = SwarmRunStore(File(context.noBackupFilesDir, "swarm")),
        promptDraftStore = SwarmPromptDraftStore(File(context.noBackupFilesDir, "swarm-prompt-draft.json")),
    )
    val agents: AgentUseCases = AgentUseCases(
        store = sessions,
        prefs = agentPreferences,
        adapters = adapters,
        autonomyDefaults = autonomyDefaults,
        activeProject = { projects.state.value.activeProject?.let { it.id to it.name } },
    )
    val attachmentImporter: AttachmentImportCoordinator = AttachmentImportCoordinator(
        scope = appScope,
        reader = AttachmentReader(ContentResolverAttachmentSource(context.applicationContext.contentResolver)),
        store = sessions,
    )

    /** Login por navegador: vive no processo, então girar a tela ou sair da tela não o cancela. */
    val login: LoginCoordinator = LoginCoordinator(appScope, LoginFlow.androidEnvironment(context))
    val improver: AgentImprover = AgentImprover(
        adapters = adapters,
        choice = { agentPreferences.improve.value },
        paused = { agentPreferences.paused.value },
        awaitRestored = { agents.awaitRestored() },
        choiceFlow = agentPreferences.improve,
        pausedFlow = agentPreferences.paused,
    )
    private val customTokenBudget = kotlinx.coroutines.flow.MutableStateFlow<Int?>(null)
    val editor: EditorSession = EditorSession(
        scope = appScope,
        improver = improver,
        payloadBuilder = PayloadBuilder(
            rules = { library.state.value.rules },
            activeProject = { projects.state.value.activeProject?.let { OriginProject(it.id, it.name, it.accessible) } },
            tokenEncoding = { settings.tokenEncoding.value },
            customTokenBudget = { customTokenBudget.value },
            availableSkills = { SkillDynamicPromptBuilder.allPromptSkills(skillCatalog.state.value.imported) },
        ),
        sourceGate = sourceGate,
        tokenEncodingFlow = settings.tokenEncoding,
        onTokenEncodingChange = settings::setTokenEncoding,
        customTokenBudgetFlow = customTokenBudget,
        onCustomTokenBudgetChange = { budget -> customTokenBudget.value = budget?.takeIf { it > 0 } },
        initialTarget = settings.optimizationTarget.value,
        onTargetChange = settings::setOptimizationTarget,
    )
    val skillPromptEnhancer: SkillPromptEnhancer = SkillPromptEnhancer(
        catalog = skillCatalog,
        improver = improver,
    )

    /** Gerações de Skills e de Enxame no escopo do processo: sair da tela não as cancela. */
    val skillGeneration = BackgroundGeneration<SkillEnhanceResult>(appScope) { SkillEnhanceResult.Failed(FailureReason.Unexpected) }
    val swarmGeneration = BackgroundGeneration<SwarmEnhanceResult>(appScope) { SwarmEnhanceResult.Failed(FailureReason.Unexpected) }
    val swarmPlans = SwarmPlans(swarm, swarmGeneration)

    /** Opções e textos do gerador de Skills: reabrir a tela não volta ao padrão. */
    val skillForm = SkillGeneratorMemory()

    init {
        keepAliveWhileBusy(
            appScope,
            listOf(
                editor.state.map { it.operation is ImproveState.Running || it.freshReader.busy },
                sessions.sessions.map { list -> list.any { it.activeRequestId != null } },
                skillGeneration.state.map { all -> all.values.any { it.busy } },
                swarmGeneration.state.map { all -> all.values.any { it.busy } },
            ),
            keepAlive,
        )
        appScope.launch { library.load() }
        appScope.launch { skillCatalog.load() }
        appScope.launch { skillSections.load() }
        appScope.launch { agents.restoration.run() }
        appScope.launch { sessions.restoreHistory(settings.historyRetentionDays.value) }
        appScope.launch { swarm.restore(settings.historyRetentionDays.value) }
    }
}
