package io.github.playertwo1.promptlens.github

import io.github.playertwo1.promptlens.project.FileChange
import io.github.playertwo1.promptlens.project.ProjectChangeset
import io.github.playertwo1.promptlens.project.sha256Hex
import java.io.File
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.test.runTest
import okhttp3.OkHttpClient
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class GitHubFlowTest {

    @get:Rule
    val tempFolder = TemporaryFolder()

    private lateinit var server: MockWebServer
    private lateinit var api: OkHttpGitHubApiClient
    private lateinit var tokenStorage: InMemoryGitHubTokenStorage
    private lateinit var accountStore: GitHubAccountStore
    private lateinit var cache: GitHubProjectCache
    private lateinit var repo: GitHubRepository

    @Before
    fun setUp() {
        server = MockWebServer()
        server.start()
        val client = OkHttpClient.Builder()
            .readTimeout(200, TimeUnit.MILLISECONDS)
            .connectTimeout(200, TimeUnit.MILLISECONDS)
            .build()
        val baseUrl = server.url("/").toString().trimEnd('/')
        api = OkHttpGitHubApiClient(client = client, apiBaseUrl = baseUrl, oauthBaseUrl = baseUrl)
        tokenStorage = InMemoryGitHubTokenStorage()
        accountStore = GitHubAccountStore(tokenStorage)
        cache = GitHubProjectCache(tempFolder.newFolder("github_cache"))
        repo = GitHubRepository(accountStore, api, cache)
    }

    @After
    fun tearDown() {
        server.shutdown()
    }

    @Test
    fun `1_account_separation_and_disconnect_invalidates_pending_operations`() = runTest {
        server.enqueue(MockResponse().setBody("""{"login":"octocat","name":"The Octocat"}""").addHeader("X-OAuth-Scopes", "repo, read:user"))
        server.enqueue(MockResponse().setBody("""[{"id":1,"name":"demo","full_name":"octocat/demo","default_branch":"main","private":false,"owner":{"login":"octocat"},"permissions":{"pull":true,"push":true}}]"""))

        val account = repo.connectWithPersonalToken("ghp_test_token_123")
        assertEquals("octocat", account.login)
        assertEquals(listOf("repo", "read:user"), account.scopes)
        assertEquals("ghp_test_token_123", accountStore.currentToken())

        val epochBeforeDisconnect = accountStore.currentEpoch()
        assertTrue(accountStore.isEpochValid(epochBeforeDisconnect))

        repo.disconnect()
        assertFalse(accountStore.state.value.isConnected)
        assertNull(accountStore.currentToken())
        assertFalse(accountStore.isEpochValid(epochBeforeDisconnect))
        assertNotEquals(epochBeforeDisconnect, accountStore.currentEpoch())
    }

    @Test
    fun `2_selective_file_fetch_and_account_repo_isolation`() = runTest {
        // Connect account 1
        server.enqueue(MockResponse().setBody("""{"login":"alice"}"""))
        server.enqueue(MockResponse().setBody("""[{"id":1,"name":"app","full_name":"alice/app","default_branch":"main","private":true,"owner":{"login":"alice"}}]"""))
        repo.connectWithPersonalToken("tok_alice")

        // Select repo & branch
        server.enqueue(MockResponse().setBody("""[{"name":"main","commit":{"sha":"abc1234567890"},"protected":true}]"""))
        server.enqueue(MockResponse().setBody("""{"tree":[{"path":"README.md","type":"blob","sha":"111","size":10},{"path":"src/Main.kt","type":"blob","sha":"222","size":20}]}"""))
        repo.selectRepository(accountStore.state.value.authorizedRepos.first())

        // Fetch only src/Main.kt (not README.md)
        val encoded = java.util.Base64.getEncoder().encodeToString("fun main() {}".toByteArray())
        server.enqueue(MockResponse().setBody("""{"content":"$encoded"}"""))
        val ctx = repo.fetchSelectiveFiles(listOf("src/Main.kt"))

        assertEquals("alice/app · main · abc1234", ctx.originLabel())
        assertEquals(listOf("src/Main.kt"), cache.listCachedFiles("alice", "alice", "app"))
        assertEquals(emptyList<String>(), cache.listCachedFiles("bob", "alice", "app"))

        val promptContext = cache.buildSelectivePromptContext(ctx, listOf("src/Main.kt"))
        assertTrue(promptContext.contains("src/Main.kt"))
        assertFalse(promptContext.contains("README.md"))
    }

    @Test
    fun `3_review_and_cancel_proposal_keeps_remote_intact`() = runTest {
        connectAndSelectRepo()
        val requestCountBefore = server.requestCount

        val changeset = sampleChangeset()
        val proposal = repo.prepareCommitProposal(
            changeset = changeset,
            workingBranch = "promptlens/fix-1",
            commitMessage = "Fix main",
        )
        assertNotEquals(proposal.editApprovalHash, proposal.pushApprovalBindingHash)
        assertNotNull(repo.workspace.value.pendingProposal)

        repo.cancelProposal()
        assertNull(repo.workspace.value.pendingProposal)
        assertEquals("Remote must not be touched when canceling", requestCountBefore, server.requestCount)
    }

    @Test
    fun `4_forbids_force_push_and_direct_write_to_default_branch`() = runTest {
        connectAndSelectRepo()
        val changeset = sampleChangeset()

        val directWriteFailed = runCatching {
            repo.prepareCommitProposal(changeset, workingBranch = "main", commitMessage = "Direct")
        }.exceptionOrNull()
        assertTrue(directWriteFailed is GitHubError.PolicyViolation)

        val proposal = repo.prepareCommitProposal(changeset, workingBranch = "feat/safe", commitMessage = "Safe")
        val forcePushFailed = runCatching {
            repo.publishService.publishProposal(
                proposal = proposal,
                approvedPushHash = proposal.pushApprovalBindingHash,
                operationEpoch = accountStore.currentEpoch(),
                force = true,
            )
        }.exceptionOrNull()
        assertTrue(forcePushFailed is GitHubError.PolicyViolation)
    }

    @Test
    fun `5_approved_push_and_single_pr_with_timeout_recovery`() = runTest {
        connectAndSelectRepo()
        val proposal = repo.prepareCommitProposal(
            changeset = sampleChangeset(),
            workingBranch = "feat/a8b",
            commitMessage = "Apply A8b change",
        )

        // 1. Revalidate base head SHA
        server.enqueue(MockResponse().setBody("""{"object":{"sha":"base_sha_123"}}"""))
        // 2. Create working branch
        server.enqueue(MockResponse().setBody("""{"ref":"refs/heads/feat/a8b","object":{"sha":"base_sha_123"}}"""))
        // 3. Get existing file SHA (404 -> new file)
        server.enqueue(MockResponse().setResponseCode(404))
        // 4. Commit file
        server.enqueue(MockResponse().setBody("""{"commit":{"sha":"commit_sha_999"}}"""))
        // 5. Create PR -> simulate SocketTimeoutException (no body / delayed)
        server.enqueue(MockResponse().setSocketPolicy(okhttp3.mockwebserver.SocketPolicy.NO_RESPONSE))
        // 6. Recovery: query open PRs -> finds the PR already created on remote!
        server.enqueue(
            MockResponse().setBody(
                """[{"number":42,"title":"A8b PR","body":"Body","state":"open","html_url":"https://github.com/octocat/demo/pull/42","head":{"ref":"feat/a8b"},"base":{"ref":"main"}}]""",
            ),
        )

        val result = repo.approveAndPublishProposal(
            approvedPushHash = proposal.pushApprovalBindingHash,
            createPrTitle = "A8b PR",
            createPrBody = "Body",
            createPrBaseBranch = "main",
        )

        assertEquals("feat/a8b", result.workingBranch)
        assertEquals("commit_sha_999", result.commitSha)
        assertEquals(42, result.pullRequest?.number)
        assertEquals("https://github.com/octocat/demo/pull/42", result.pullRequest?.htmlUrl)
        assertNull(repo.workspace.value.pendingProposal)
    }

    @Test
    fun `6_handles_revoked_rate_limit_protected_and_divergence_preserving_proposal`() = runTest {
        connectAndSelectRepo()
        val proposal = repo.prepareCommitProposal(
            changeset = sampleChangeset(),
            workingBranch = "feat/err",
            commitMessage = "Test errors",
        )

        // Divergence on base head SHA
        server.enqueue(MockResponse().setBody("""{"object":{"sha":"other_sha_456"}}"""))
        val divErr = runCatching {
            repo.approveAndPublishProposal(proposal.pushApprovalBindingHash)
        }.exceptionOrNull()
        assertTrue(divErr is GitHubError.Divergence)
        assertNotNull("Proposal must be preserved on divergence", repo.workspace.value.pendingProposal)

        // Revoked access (401)
        server.enqueue(MockResponse().setResponseCode(401).setBody("""{"message":"Bad credentials"}"""))
        val authErr = runCatching {
            repo.approveAndPublishProposal(proposal.pushApprovalBindingHash)
        }.exceptionOrNull()
        assertTrue(authErr is GitHubError.AccessRevoked)
        assertNotNull(repo.workspace.value.pendingProposal)

        // Rate limit (429)
        server.enqueue(MockResponse().setResponseCode(429).addHeader("Retry-After", "60").setBody("""{"message":"rate limit"}"""))
        val rateErr = runCatching {
            repo.approveAndPublishProposal(proposal.pushApprovalBindingHash)
        }.exceptionOrNull()
        assertTrue(rateErr is GitHubError.RateLimited)
        assertNotNull(repo.workspace.value.pendingProposal)

        // Protected branch (422)
        server.enqueue(MockResponse().setResponseCode(422).setBody("""{"message":"Protected branch update failed"}"""))
        val protErr = runCatching {
            repo.approveAndPublishProposal(proposal.pushApprovalBindingHash)
        }.exceptionOrNull()
        assertTrue(protErr is GitHubError.ProtectedBranch)
        assertNotNull(repo.workspace.value.pendingProposal)
    }

    private suspend fun connectAndSelectRepo() {
        server.enqueue(MockResponse().setBody("""{"login":"octocat"}"""))
        server.enqueue(MockResponse().setBody("""[{"id":1,"name":"demo","full_name":"octocat/demo","default_branch":"main","private":false,"owner":{"login":"octocat"}}]"""))
        repo.connectWithPersonalToken("ghp_tok")

        server.enqueue(MockResponse().setBody("""[{"name":"main","commit":{"sha":"base_sha_123"},"protected":true}]"""))
        server.enqueue(MockResponse().setBody("""{"tree":[{"path":"src/Main.kt","type":"blob","sha":"111","size":10}]}"""))
        repo.selectRepository(accountStore.state.value.authorizedRepos.first())
    }

    private fun sampleChangeset(): ProjectChangeset {
        val old = "fun main() {}"
        val new = "fun main() { println(\"hi\") }"
        return ProjectChangeset(
            id = "cs-1",
            projectId = "octocat/demo",
            sessionId = "sess-1",
            changes = listOf(
                FileChange(
                    relativePath = "src/Main.kt",
                    originalContent = old,
                    newContent = new,
                    originalHash = sha256Hex(old),
                    rationale = "Test change",
                    selected = true,
                    rejected = false,
                ),
            ),
        )
    }
}
