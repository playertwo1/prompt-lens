package io.github.playertwo1.promptlens.github

import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.project.FileChange
import io.github.playertwo1.promptlens.project.ProjectChangeset
import io.github.playertwo1.promptlens.project.sha256Hex
import io.github.playertwo1.promptlens.ui.github.GitHubPanel
import java.io.File
import kotlinx.coroutines.launch
import okhttp3.OkHttpClient
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import org.junit.After
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class A8bGitHubFlowTest {

    @get:Rule
    val composeRule = createComposeRule()

    private lateinit var server: MockWebServer
    private lateinit var repo: GitHubRepository

    @Before
    fun setUp() {
        server = MockWebServer()
        server.start()
        val baseUrl = server.url("/").toString().trimEnd('/')
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val cacheDir = File(context.cacheDir, "a8b_test_cache").apply { deleteRecursively() }
        repo = GitHubRepository(
            accountStore = GitHubAccountStore(InMemoryGitHubTokenStorage()),
            api = OkHttpGitHubApiClient(OkHttpClient(), apiBaseUrl = baseUrl, oauthBaseUrl = baseUrl),
            cache = GitHubProjectCache(cacheDir),
        )
    }

    @After
    fun tearDown() {
        server.shutdown()
    }

    @Test
    fun fullGitHubFlow_connect_select_propose_publish_pr() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val connectLabel = context.getString(R.string.github_connect_pat)
        val approveLabel = context.getString(R.string.github_proposal_approve_push)
        val prTitleLabel = context.getString(R.string.github_pr_create_title)

        // Enqueue responses for connect + select repo + publish + PR
        server.enqueue(MockResponse().setBody("""{"login":"octocat"}"""))
        server.enqueue(MockResponse().setBody("""[{"id":1,"name":"demo","full_name":"octocat/demo","default_branch":"main","private":false,"owner":{"login":"octocat"}}]"""))
        server.enqueue(MockResponse().setBody("""[{"name":"main","commit":{"sha":"base_sha_123"},"protected":true}]"""))
        server.enqueue(MockResponse().setBody("""{"tree":[{"path":"src/Main.kt","type":"blob","sha":"111","size":10}]}"""))
        server.enqueue(MockResponse().setBody("""{"object":{"sha":"base_sha_123"}}"""))
        server.enqueue(MockResponse().setBody("""{"ref":"refs/heads/feat/ui","object":{"sha":"base_sha_123"}}"""))
        server.enqueue(MockResponse().setResponseCode(404))
        server.enqueue(MockResponse().setBody("""{"commit":{"sha":"commit_sha_777"}}"""))
        server.enqueue(
            MockResponse().setBody(
                """{"number":7,"title":"UI PR","body":"","state":"open","html_url":"https://github.com/octocat/demo/pull/7","head":{"ref":"feat/ui"},"base":{"ref":"main"}}""",
            ),
        )

        composeRule.setContent {
            val scope = rememberCoroutineScope()
            val accountState by repo.accountStore.state.collectAsState()
            val workspaceState by repo.workspace.collectAsState()

            GitHubPanel(
                accountState = accountState,
                workspaceState = workspaceState,
                onConnectToken = { token -> scope.launch { repo.connectWithPersonalToken(token) } },
                onDisconnect = { repo.disconnect() },
                onSelectRepo = { selected ->
                    scope.launch {
                        repo.selectRepository(selected)
                        val old = "fun main() {}"
                        val new = "fun main() { println(1) }"
                        repo.prepareCommitProposal(
                            changeset = ProjectChangeset(
                                id = "cs-ui",
                                projectId = selected.fullName,
                                sessionId = "s-ui",
                                changes = listOf(
                                    FileChange("src/Main.kt", old, new, sha256Hex(old), rationale = "UI test", selected = true, rejected = false),
                                ),
                            ),
                            workingBranch = "feat/ui",
                            commitMessage = "UI commit",
                        )
                    }
                },
                onApproveAndPublish = { hash, title, body, base ->
                    scope.launch { repo.approveAndPublishProposal(hash, title, body, base) }
                },
                onCancelProposal = { repo.cancelProposal() },
            )
        }

        composeRule.onNodeWithText(connectLabel).performTextInput("ghp_ui_token")
        composeRule.onNodeWithText(connectLabel).performClick()

        composeRule.waitUntil(5_000) { repo.accountStore.state.value.isConnected }
        composeRule.onNodeWithText("octocat/demo (main)").performClick()

        composeRule.waitUntil(5_000) { repo.workspace.value.pendingProposal != null }
        composeRule.onNodeWithText(prTitleLabel).performTextInput("UI PR")
        composeRule.onNodeWithText(approveLabel).performClick()

        composeRule.waitUntil(5_000) { repo.workspace.value.publishResult != null }
        composeRule.onNodeWithText(
            context.getString(R.string.github_pr_confirmed, 7, "https://github.com/octocat/demo/pull/7"),
        ).assertIsDisplayed()
    }
}
