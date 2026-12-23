package io.github.playertwo1.promptlens

import android.content.Context
import io.github.playertwo1.promptlens.agent.AgentAdapter
import io.github.playertwo1.promptlens.agent.AgentImprover
import io.github.playertwo1.promptlens.agent.AgentPreferences
import io.github.playertwo1.promptlens.agent.AgentUseCases
import io.github.playertwo1.promptlens.agent.AttachmentImportCoordinator
import io.github.playertwo1.promptlens.agent.autonomy.AutonomyDefaults
import io.github.playertwo1.promptlens.agent.autonomy.EffectExecutor
import io.github.playertwo1.promptlens.agent.autonomy.SharedPreferencesStore
import io.github.playertwo1.promptlens.agent.LoginCoordinator
import io.github.playertwo1.promptlens.agent.LoginFlow
import io.github.playertwo1.promptlens.agent.ProviderRegistry
import io.github.playertwo1.promptlens.agent.SessionStore
import io.github.playertwo1.promptlens.agent.simulatedEffectExecutor
import io.github.playertwo1.promptlens.editor.AttachmentReader
import io.github.playertwo1.promptlens.editor.ContentResolverAttachmentSource
import io.github.playertwo1.promptlens.editor.EditorSession
import io.github.playertwo1.promptlens.editor.PayloadBuilder
import io.github.playertwo1.promptlens.github.GitHubAccountStore
import io.github.playertwo1.promptlens.github.GitHubController
import io.github.playertwo1.promptlens.github.GitHubProjectCache
import io.github.playertwo1.promptlens.github.GitHubRepository
import io.github.playertwo1.promptlens.github.KeystoreGitHubTokenStorage
import io.github.playertwo1.promptlens.github.OkHttpGitHubApiClient
import io.github.playertwo1.promptlens.library.AndroidLibraryFile
import io.github.playertwo1.promptlens.library.LibraryRepository
import io.github.playertwo1.promptlens.library.LibraryStore
import io.github.playertwo1.promptlens.project.ProjectRepository
import io.github.playertwo1.promptlens.settings.SettingsStore
import java.io.File
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch

/**
 * Grafo de dependências manual. Editor, biblioteca e sessões vivem enquanto o processo viver, então
 * rotação e recriação da Activity não repetem uma melhoria nem uma resposta em andamento.
 * [adapters] é injetável em teste; o registro real fica em [ProviderRegistry].
 */
class AppGraph(
    context: Context,
    val adapters: List<AgentAdapter> = ProviderRegistry.adapters(context),
    appScope: CoroutineScope = CoroutineScope(SupervisorJob() + Dispatchers.Default),
) {
    val settings: SettingsStore = SettingsStore(context)
    val projects: ProjectRepository = ProjectRepository(context, scope = appScope)
    val github: GitHubRepository by lazy {
        GitHubRepository(
            accountStore = GitHubAccountStore(KeystoreGitHubTokenStorage(context)),
            api = OkHttpGitHubApiClient(),
            cache = GitHubProjectCache(File(context.filesDir, "github_cache")),
            oauthClientId = BuildConfig.GITHUB_OAUTH_CLIENT_ID,
        )
    }

    /** Controlador GitHub no escopo do processo: OAuth Device Flow sobrevive a rotação e troca de app. */
    val githubController: GitHubController by lazy { GitHubController(github, appScope) }
    val library: LibraryRepository = LibraryRepository(
        store = LibraryStore(AndroidLibraryFile(File(context.filesDir, AndroidLibraryFile.FILE_NAME))),
        scope = appScope,
    )
    val agentPreferences: AgentPreferences = AgentPreferences(context)
    /** Modo de autonomia padrão por conta e projeto. Só vale para sessões novas. */
    val autonomyDefaults: AutonomyDefaults = AutonomyDefaults(SharedPreferencesStore(context))
    /** Quem produz efeitos: simulado em debug, "sem ferramentas" no release. Não há ferramentas reais nesta versão. */
    val effectExecutor: EffectExecutor = simulatedEffectExecutor()
    val sessions: SessionStore = SessionStore(
        scope = appScope,
        adapters = adapters,
        pausedAccounts = agentPreferences.paused,
        defaultMode = { account, projectId -> autonomyDefaults.defaultFor(account, projectId) },
        effectExecutor = effectExecutor,
    )
    val agents: AgentUseCases = AgentUseCases(sessions, agentPreferences, adapters, autonomyDefaults)
    val attachmentImporter: AttachmentImportCoordinator = AttachmentImportCoordinator(
        scope = appScope,
        reader = AttachmentReader(ContentResolverAttachmentSource(context.applicationContext.contentResolver)),
        store = sessions,
    )

    /** Login por navegador: vive no processo, então girar a tela ou sair da tela não o cancela. */
    val login: LoginCoordinator = LoginCoordinator(appScope, LoginFlow.androidEnvironment(context))
    val editor: EditorSession = EditorSession(
        scope = appScope,
        improver = AgentImprover(
            adapters = adapters,
            choice = { agentPreferences.improve.value },
            paused = { agentPreferences.paused.value },
            awaitRestored = { agents.awaitRestored() },
            choiceFlow = agentPreferences.improve,
            pausedFlow = agentPreferences.paused,
        ),
        payloadBuilder = PayloadBuilder(rules = { library.state.value.rules }),
    )

    init {
        appScope.launch { library.load() }
        appScope.launch { agents.restoration.run() }
    }
}
