package io.github.playertwo1.promptlens

import android.content.Context
import android.content.ContextWrapper
import android.content.Intent
import android.content.SharedPreferences
import android.graphics.Bitmap
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.hasScrollToIndexAction
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.performTextInput
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import io.github.playertwo1.promptlens.github.GitHubAccountStore
import io.github.playertwo1.promptlens.github.GitHubProjectCache
import io.github.playertwo1.promptlens.github.GitHubRepository
import io.github.playertwo1.promptlens.github.KeystoreGitHubTokenStorage
import io.github.playertwo1.promptlens.github.OkHttpGitHubApiClient
import io.github.playertwo1.promptlens.project.ProjectRef
import io.github.playertwo1.promptlens.sources.ConsentPrompt
import io.github.playertwo1.promptlens.sources.DriveAuth
import io.github.playertwo1.promptlens.sources.DriveAuthorizer
import io.github.playertwo1.promptlens.sources.DriveClient
import io.github.playertwo1.promptlens.sources.DriveFlow
import io.github.playertwo1.promptlens.sources.GitHubAccess
import io.github.playertwo1.promptlens.sources.GitHubLinker
import io.github.playertwo1.promptlens.sources.GitHubSourceClient
import io.github.playertwo1.promptlens.sources.KeystoreDriveAccounts
import io.github.playertwo1.promptlens.sources.KeystoreGitHubSourceAccounts
import io.github.playertwo1.promptlens.sources.KeystoreSourceCipher
import io.github.playertwo1.promptlens.sources.ProjectSources
import io.github.playertwo1.promptlens.sources.SourceAttachmentId
import io.github.playertwo1.promptlens.sources.SourceCache
import io.github.playertwo1.promptlens.sources.SourceStore
import io.github.playertwo1.promptlens.ui.navigation.ConversaFrame
import io.github.playertwo1.promptlens.ui.navigation.DetailFrame
import io.github.playertwo1.promptlens.ui.project.ProjectSourcesContent
import io.github.playertwo1.promptlens.ui.project.SourcePreviewContent
import io.github.playertwo1.promptlens.ui.theme.LensTheme
import io.github.playertwo1.promptlens.ui.theme.PromptLensTheme
import io.github.playertwo1.promptlens.ui.theme.ThemeMode
import java.io.File
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.runBlocking
import okhttp3.mockwebserver.Dispatcher
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import okhttp3.mockwebserver.RecordedRequest
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Telas A08 a A12 no aparelho, com Keystore, HTTP e arquivos reais. Só o Google e o GitHub são locais: a
 * autorização de verdade depende do registro do aplicativo e faz parte do CPE3 e do CPE4.
 */
@RunWith(AndroidJUnit4::class)
class SourcesFlowTest {
    @get:Rule
    val rule = createComposeRule()

    private val context = InstrumentationRegistry.getInstrumentation().targetContext
    private val graph = (context.applicationContext as PromptLensApp).graph
    private val dir = File(context.cacheDir, "sources-flow-test")
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private val server = MockWebServer()
    @Volatile private var granted = true
    private var openSource by mutableStateOf<String?>(null)
    private var theme by mutableStateOf(ThemeMode.Dark)
    private var used = false
    private lateinit var sources: ProjectSources
    private lateinit var gitHub: GitHubLinker

    private val authorizer = object : DriveAuthorizer {
        override suspend fun pick(email: String?, fileIds: List<String>): DriveAuth = finish(null)
        override fun finish(data: Intent?): DriveAuth = DriveAuth.Granted("t", listOf("briefing", "reuniao", "foto"))
        override suspend fun silent(email: String): DriveAuth =
            if (granted) DriveAuth.Granted("t") else DriveAuth.NeedsUser(ConsentPrompt(null))
        override suspend fun clear(token: String) = Unit
        override suspend fun revoke(email: String): Boolean = true
    }

    @Before
    fun setUp() {
        dir.deleteRecursively()
        graph.editor.updateText("")
        graph.editor.state.value.draft.attachments.forEach { graph.editor.removeAttachment(it.id) }
        server.dispatcher = object : Dispatcher() {
            override fun dispatch(request: RecordedRequest): MockResponse {
                if (!granted) return MockResponse().setResponseCode(401)
                val path = request.requestUrl!!.encodedPath
                gitHubAnswer(path)?.let { return MockResponse().setBody(it) }
                return when {
                    path.endsWith("/about") -> MockResponse().setBody("""{"user":{"permissionId":"p1","displayName":"Trabalho","emailAddress":"teste@example.com"}}""")
                    path.endsWith("/export") -> MockResponse().setBody(BRIEFING)
                    path.endsWith("/briefing") -> meta("Briefing da busca", DriveClient.MIME_GOOGLE_DOC)
                    path.endsWith("/reuniao") -> meta("Reunião do piloto", DriveClient.MIME_GOOGLE_DOC)
                    else -> meta("Foto da equipe", "image/png")
                }
            }
        }
        server.start()
        val base = server.url("/").toString().trimEnd('/')
        val repository = GitHubRepository(
            accountStore = GitHubAccountStore(KeystoreGitHubTokenStorage(IsolatedPrefs(context))),
            api = OkHttpGitHubApiClient(apiBaseUrl = base, oauthBaseUrl = base),
            cache = GitHubProjectCache(File(dir, "antigo")),
        )
        val access = GitHubAccess({ repository }, KeystoreGitHubSourceAccounts(dir)) { GitHubSourceClient(it, baseUrl = base) }
        sources = ProjectSources(
            scope = scope,
            store = SourceStore(File(dir, "sources.json")),
            cache = SourceCache(File(dir, "cache"), KeystoreSourceCipher()),
            accounts = KeystoreDriveAccounts(dir),
            authorizer = authorizer,
            driveClient = { token -> DriveClient(token, baseUrl = server.url("/drive/v3").toString()) },
            github = access,
            onBlocked = { graph.editor.dropSources(it) },
        )
        gitHub = GitHubLinker(scope, access, sources)
    }

    @After
    fun tearDown() {
        scope.cancel()
        server.shutdown()
        dir.deleteRecursively()
    }

    private fun meta(name: String, mime: String) =
        MockResponse().setBody("""{"id":"x","name":"$name","mimeType":"$mime","version":"12","capabilities":{"canDownload":true}}""")

    private fun str(id: Int, vararg args: Any): String = context.getString(id, *args)

    private fun plural(id: Int, n: Int): String = context.resources.getQuantityString(id, n, n)

    private fun waitText(text: String, millis: Long = 10_000) =
        rule.waitUntil(millis) { rule.onAllNodes(hasText(text, substring = true)).fetchSemanticsNodes().isNotEmpty() }

    /** Guarda a tela nos dois temas para comparar com a referência. */
    private fun shot(name: String) {
        val out = File(context.getExternalFilesDir(null), "qa").apply { mkdirs() }
        listOf(ThemeMode.Dark to "escuro", ThemeMode.Light to "claro").forEach { (mode, label) ->
            rule.runOnIdle { theme = mode }
            rule.waitForIdle()
            File(out, "$name-$label.png").outputStream().use {
                rule.onRoot().captureToImage().asAndroidBitmap().compress(Bitmap.CompressFormat.PNG, 100, it)
            }
        }
    }

    private fun show() = rule.setContent {
        PromptLensTheme(mode = theme) {
            Box(Modifier.fillMaxSize().background(LensTheme.colors.background)) {
                val source = openSource
                if (source == null) {
                    DetailFrame(title = str(R.string.area_projetos), onBack = {}, onOpenSettings = {}) {
                        ProjectSourcesContent(sources, gitHub, ProjectRef("atlas", "Atlas", "", 0L), "atlas", onOpenSource = { openSource = it })
                    }
                } else {
                    ConversaFrame(title = str(R.string.area_projetos), onBack = {}, onOpenSettings = {}) {
                        SourcePreviewContent(sources, gitHub, graph.sessions, graph.editor, "atlas", source, onUsed = { used = true }, onClosed = { openSource = null })
                    }
                }
            }
        }
    }

    @Test
    fun linkReviewUseAndRevoke() {
        show()
        rule.onNodeWithText(str(R.string.sources_empty)).assertExists()
        shot("A08-vazio")
        rule.onNodeWithText(str(R.string.drive_connect)).performScrollTo().performClick()

        waitText("Briefing da busca")
        rule.onNodeWithText(str(R.string.source_unsupported)).assertExists()
        rule.onNodeWithText("Reunião do piloto").performClick()
        shot("A09")
        assertTrue(sources.state.value.sources.isEmpty())
        rule.onNodeWithText(plural(R.plurals.drive_link, 1)).performScrollTo().performClick()

        waitText(str(R.string.sources_here))
        waitText("Briefing da busca")
        assertEquals(1, sources.state.value.sources.size)
        shot("A08-vinculado")
        rule.onNodeWithText("Briefing da busca").performScrollTo().performClick()

        waitText("Ao voltar de uma página")
        // O segredo nunca aparece, nem antes de marcar.
        assertTrue(rule.onAllNodes(hasText(SECRET, substring = true)).fetchSemanticsNodes().isEmpty())
        rule.onNode(hasText("Ao voltar", substring = true) and hasClickAction()).performClick()
        rule.onNode(hasScrollToIndexAction()).performScrollToNode(hasText("Chave de teste", substring = true))
        rule.onNode(hasText("Chave de teste", substring = true) and hasClickAction()).performClick()
        rule.onNode(hasScrollToIndexAction()).performScrollToNode(hasText(str(R.string.source_use)))
        shot("A10-uso")
        rule.onNodeWithText(plural(R.plurals.source_masked, 1)).assertExists()
        rule.onNodeWithText(str(R.string.source_use)).performScrollTo().assertIsEnabled().performClick()
        rule.waitForIdle()
        assertTrue(used)
        val attachment = graph.editor.state.value.draft.attachments.single()
        assertTrue(attachment.text, attachment.text.startsWith("Ao voltar") && attachment.text.contains("[…]"))
        assertFalse(attachment.text.contains(SECRET))
        assertTrue(SourceAttachmentId.parse(attachment.id) != null)

        // Revogação: a tela explica, a cópia some e o rascunho perde o trecho.
        granted = false
        rule.runOnIdle { openSource = null }
        rule.waitForIdle()
        rule.onNodeWithText("Briefing da busca").performScrollTo().performClick()
        waitText(str(R.string.source_blocked_reauth))
        shot("A10-revogado")
        assertTrue(graph.editor.state.value.draft.attachments.isEmpty())
        assertTrue(File(dir, "cache").walkTopDown().none { it.isFile })

        granted = true
        rule.onNodeWithText(str(R.string.source_reconnect)).performClick()
        rule.waitUntil(10_000) { sources.flow.value is DriveFlow.Choosing || sources.flow.value is DriveFlow.Idle }
        waitText("Ao voltar de uma página")
        shot("A10")
    }

    private var head = C1

    private fun gitHubAnswer(path: String): String? {
        val repo = { id: Int, name: String, language: String, private: Boolean ->
            """{"id":$id,"full_name":"$name","name":"x","owner":{"login":"atlas"},"default_branch":"main","private":$private,"language":"$language","permissions":{"pull":true}}"""
        }
        val file = { name: String, sha: String, size: Int -> """{"path":"$name","mode":"100644","type":"blob","sha":"$sha","size":$size}""" }
        return when (path) {
            "/user" -> """{"id":7,"login":"equipe-atlas"}"""
            "/user/repos" -> listOf(repo(42, "atlas/mobile", "Kotlin", true), repo(43, "atlas/api", "Rust", true), repo(44, "atlas/docs", "Markdown", false)).toString()
            "/repositories/42" -> repo(42, "atlas/mobile", "Kotlin", true)
            "/repositories/42/branches" -> """[{"name":"main"},{"name":"busca"}]"""
            "/repositories/42/git/ref/heads/main" -> """{"object":{"sha":"$head"}}"""
            "/repositories/42/git/trees/$C1" -> """{"tree":[{"path":"tests","mode":"040000","type":"tree","sha":"$C2"},${file("README.md", B1, 2048)},${file("SearchState.kt", B2, 3072)},${file(".env", B2, 40)}]}"""
            "/repositories/42/git/trees/$C2" -> """{"tree":[${file("README.md", B2, 2048)}]}"""
            "/repositories/42/git/blobs/$B1" -> "# Atlas\n\nA busca preserva os filtros."
            "/repositories/42/git/blobs/$B2" -> "# Atlas\n\nA busca preserva os filtros e a ordem.\n\nChave: $SECRET"
            else -> null
        }
    }

    @Test
    fun linkARepositoryFileReviewTheUpdateAndDisconnect() {
        show()
        rule.onNodeWithText(str(R.string.gh_connect)).performScrollTo().performClick()
        rule.onNodeWithText(str(R.string.gh_fail_not_configured)).assertExists()
        rule.onNode(hasSetTextAction()).performScrollTo().performTextInput("t-equipe")
        rule.onNodeWithText(str(R.string.gh_token_use)).performScrollTo().performClick()
        waitText("atlas/docs")
        rule.onNodeWithText("atlas/mobile").performClick()
        waitText("main · c1c1c1c")
        shot("A11")
        rule.onNodeWithText(str(R.string.gh_choose_files)).performScrollTo().performClick()
        waitText("SearchState.kt")
        rule.onNodeWithText(str(R.string.gh_file_protected)).assertExists()
        rule.onNodeWithText("README.md").performClick()
        shot("A12")
        assertTrue(sources.state.value.sources.isEmpty())
        rule.onNodeWithText(str(R.string.gh_link, "Atlas")).performScrollTo().performClick()

        waitText(str(R.string.sources_here))
        shot("A08-github")
        rule.onNodeWithText("README.md").performScrollTo().performClick()
        waitText("A busca preserva os filtros.")
        rule.onNodeWithText(str(R.string.gh_update_check)).performClick()
        waitText(str(R.string.gh_update_none))
        head = C2
        rule.onNodeWithText(str(R.string.gh_update_check)).performClick()
        waitText("filtros e a ordem.")
        assertTrue(rule.onAllNodes(hasText(SECRET, substring = true)).fetchSemanticsNodes().isEmpty())
        assertEquals(C1, sources.state.value.sources.single().revision)
        shot("A10-github-atualizacao")
        rule.onNodeWithText(str(R.string.gh_update_apply, "c2c2c2c")).performClick()
        rule.waitUntil(10_000) { sources.state.value.sources.single().revision == C2 }
        waitText(str(R.string.gh_update_check))
        rule.onNode(hasText("filtros e a ordem.", substring = true) and hasClickAction()).performClick()
        rule.onNode(hasScrollToIndexAction()).performScrollToNode(hasText(str(R.string.source_use)))
        rule.onNodeWithText(str(R.string.source_use)).performClick()
        rule.waitForIdle()
        val attachment = graph.editor.state.value.draft.attachments.single()
        assertTrue(attachment.name, attachment.name.startsWith("atlas-mobile-README.md (GitHub, ") && "c2c2c2c" in attachment.name)

        runBlocking { assertTrue(gitHub.disconnect(gitHub.accounts.value.single())) }
        assertTrue(graph.editor.state.value.draft.attachments.isEmpty())
        assertEquals(1, sources.state.value.sources.size)
    }

    /** Preferências próprias do teste: a conta real de quem usa o aparelho não é tocada. */
    private class IsolatedPrefs(base: Context) : ContextWrapper(base) {
        override fun getApplicationContext(): Context = this
        override fun getSharedPreferences(name: String, mode: Int): SharedPreferences = super.getSharedPreferences("teste_$name", mode)
    }

    private companion object {
        val C1 = "c1".repeat(20)
        val C2 = "c2".repeat(20)
        val B1 = "b1".repeat(20)
        val B2 = "b2".repeat(20)
        const val SECRET = "ghp_SinteticoParaTeste0123456789ABCDEFabcd"
        const val BRIEFING = "Ao voltar de uma página de produto, a busca deve preservar a categoria e a faixa de preço escolhidas.\n\n" +
            "O histórico recente fica disponível no campo de busca.\n\nChave de teste: $SECRET\n\nFim do documento."
    }
}
