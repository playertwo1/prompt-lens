package io.github.playertwo1.promptlens.github

import java.nio.charset.StandardCharsets
import kotlinx.coroutines.runBlocking
import okhttp3.mockwebserver.Dispatcher
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import okhttp3.mockwebserver.RecordedRequest
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Before
import org.junit.Test

class Marco6GitHubAdvancedTest {

    private lateinit var server: MockWebServer
    private lateinit var api: OkHttpGitHubApiClient
    private lateinit var tokenStorage: InMemoryGitHubTokenStorage
    private lateinit var multiStore: GitHubMultiAccountStore
    private lateinit var central: GitHubCentralService
    private lateinit var actions: GitHubActionsService
    private lateinit var review: GitHubReviewService
    private lateinit var release: GitHubReleaseService

    @Before
    fun setUp() {
        server = MockWebServer()
        server.start()
        val baseUrl = server.url("/").toString().trimEnd('/')
        api = OkHttpGitHubApiClient(apiBaseUrl = baseUrl, oauthBaseUrl = baseUrl)
        tokenStorage = InMemoryGitHubTokenStorage()
        multiStore = GitHubMultiAccountStore(tokenStorage)
        central = GitHubCentralService(api, multiStore)
        actions = GitHubActionsService(api, multiStore)
        review = GitHubReviewService(api, multiStore)
        release = GitHubReleaseService(api, multiStore)
    }

    @After
    fun tearDown() {
        server.shutdown()
    }

    @Test
    fun a8d_multiAccountIsolation_and_disconnectOnlyAffectsTarget() {
        val alice = GitHubAccount(login = "alice", scopes = listOf("repo"))
        val bob = GitHubAccount(login = "bob", scopes = listOf("repo"))
        val aliceRepo = GitHubRepoSummary(1L, "alice", "app", "alice/app", "main", false)
        val bobRepo = GitHubRepoSummary(2L, "bob", "lib", "bob/lib", "main", true)

        multiStore.addOrUpdateAccount(alice, "tok-alice", listOf(aliceRepo), makeActive = true)
        multiStore.addOrUpdateAccount(bob, "tok-bob", listOf(bobRepo), makeActive = false)

        assertEquals("alice", multiStore.snapshot.value.activeLogin)
        assertEquals("tok-alice", multiStore.tokenFor("alice"))
        assertEquals("tok-bob", multiStore.tokenFor("bob"))
        assertEquals(1, central.searchRepositories("alice", GitHubRepoFilter(query = "app")).size)
        assertEquals(0, central.searchRepositories("alice", GitHubRepoFilter(query = "lib")).size)

        multiStore.disconnectAccount("alice")
        assertNull(multiStore.tokenFor("alice"))
        assertEquals("tok-bob", multiStore.tokenFor("bob"))
        assertEquals("bob", multiStore.snapshot.value.activeLogin)
    }

    @Test
    fun a8d_issues_and_branches_requireConfirmation_and_blockDefaultBranchDelete() = runBlocking {
        val alice = GitHubAccount(login = "alice", scopes = listOf("repo"))
        multiStore.addOrUpdateAccount(alice, "tok-alice")

        server.dispatcher = object : Dispatcher() {
            override fun dispatch(request: RecordedRequest): MockResponse {
                val path = request.path.orEmpty()
                return when {
                    request.method == "GET" && path.startsWith("/repos/alice/app/issues") -> MockResponse()
                        .setResponseCode(200)
                        .setBody(
                            """
                            [
                              {"number": 10, "title": "Bug", "body": "Details", "state": "open", "html_url": "https://github.com/alice/app/issues/10", "user": {"login": "alice"}},
                              {"number": 11, "title": "PR item", "body": "", "state": "open", "html_url": "https://github.com/alice/app/pull/11", "user": {"login": "bob"}, "pull_request": {}}
                            ]
                            """.trimIndent(),
                        )
                    request.method == "POST" && path == "/repos/alice/app/issues" -> {
                        val reqBody = request.body.readUtf8()
                        assertFalse(reqBody.contains("ghp_1234567890123456789012345"))
                        MockResponse().setResponseCode(201).setBody(
                            """{"number": 12, "title": "New", "body": "Token [REDACTED]", "state": "open", "html_url": "https://github.com/alice/app/issues/12", "user": {"login": "alice"}}""",
                        )
                    }
                    request.method == "POST" && path == "/repos/alice/app/git/refs" -> MockResponse()
                        .setResponseCode(201)
                        .setBody("""{"ref": "refs/heads/feat/a8d"}""")
                    else -> MockResponse().setResponseCode(404)
                }
            }
        }

        val issues = central.listIssues("alice", "alice", "app")
        assertEquals(1, issues.size)
        assertEquals(10, issues.first().number)

        try {
            central.createIssue(
                login = "alice",
                owner = "alice",
                repo = "app",
                title = "New",
                body = "secret ghp_1234567890123456789012345",
                confirmation = ExplicitConfirmation(confirmed = false),
            )
            fail("Expected PolicyViolation without confirmation")
        } catch (_: GitHubError.PolicyViolation) {
            // expected
        }

        val created = central.createIssue(
            login = "alice",
            owner = "alice",
            repo = "app",
            title = "New",
            body = "secret ghp_1234567890123456789012345",
            confirmation = ExplicitConfirmation(confirmed = true),
        )
        assertEquals(12, created.number)

        val branch = central.createBranch("alice", "alice", "app", "feat/a8d", "sha1234")
        assertEquals("feat/a8d", branch.name)

        try {
            central.deleteBranch(
                login = "alice",
                owner = "alice",
                repo = "app",
                branchName = "main",
                defaultBranch = "main",
                isProtected = false,
                confirmation = ExplicitConfirmation(confirmed = true),
            )
            fail("Expected ProtectedBranch when deleting default branch")
        } catch (_: GitHubError.ProtectedBranch) {
            // expected
        }
    }

    @Test
    fun a8f_actions_sanitizesLogs_and_requiresConfirmationForRerun() = runBlocking {
        val alice = GitHubAccount(login = "alice", scopes = listOf("repo"))
        multiStore.addOrUpdateAccount(alice, "tok-alice")

        server.dispatcher = object : Dispatcher() {
            override fun dispatch(request: RecordedRequest): MockResponse {
                val path = request.path.orEmpty()
                return when {
                    request.method == "GET" && path.startsWith("/repos/alice/app/actions/runs") -> MockResponse()
                        .setResponseCode(200)
                        .setBody(
                            """
                            {
                              "workflow_runs": [
                                {"id": 100, "name": "CI", "head_branch": "feat/x", "head_sha": "sha-target", "status": "completed", "conclusion": "failure", "html_url": "https://github.com/alice/app/actions/runs/100"},
                                {"id": 101, "name": "CI", "head_branch": "feat/x", "head_sha": "sha-other", "status": "completed", "conclusion": "success", "html_url": "https://github.com/alice/app/actions/runs/101"}
                              ]
                            }
                            """.trimIndent(),
                        )
                    request.method == "GET" && path == "/repos/alice/app/actions/jobs/55/logs" -> MockResponse()
                        .setResponseCode(200)
                        .setBody("line 1\nAuthorization: Bearer super_secret_token_value_12345\nerror: failed")
                    request.method == "POST" && path == "/repos/alice/app/actions/runs/100/rerun" -> MockResponse()
                        .setResponseCode(201)
                        .setBody("{}")
                    else -> MockResponse().setResponseCode(404)
                }
            }
        }

        val runs = actions.listWorkflowRunsForSha("alice", "alice", "app", "feat/x", "sha-target")
        assertEquals(1, runs.size)
        assertEquals("failure", runs.first().conclusion)

        val log = actions.fetchSanitizedFailureLog("alice", "alice", "app", 55L)
        assertFalse(log.contains("super_secret_token_value_12345"))
        assertTrue(log.contains("[REDACTED]"))

        try {
            actions.rerunWorkflow("alice", "alice", "app", 100L, ExplicitConfirmation(confirmed = false))
            fail("Expected PolicyViolation without confirmation")
        } catch (_: GitHubError.PolicyViolation) {
            // expected
        }

        actions.rerunWorkflow("alice", "alice", "app", 100L, ExplicitConfirmation(confirmed = true))
    }

    @Test
    fun a8e_review_blocksMergeOnConflictOrFailingCheck_and_requiresExactHeadSha() = runBlocking {
        val alice = GitHubAccount(login = "alice", scopes = listOf("repo"))
        multiStore.addOrUpdateAccount(alice, "tok-alice")

        var mergeableState = "dirty"
        var mergeable = false
        var checkConclusion = "failure"
        var remoteHeadSha = "sha-head-1"

        server.dispatcher = object : Dispatcher() {
            override fun dispatch(request: RecordedRequest): MockResponse {
                val path = request.path.orEmpty()
                return when {
                    request.method == "GET" && path == "/repos/alice/app/pulls/7" -> MockResponse()
                        .setResponseCode(200)
                        .setBody(
                            """
                            {
                              "number": 7,
                              "title": "Fix",
                              "body": "Body",
                              "head": {"ref": "feat/fix", "sha": "$remoteHeadSha"},
                              "base": {"ref": "main", "sha": "sha-base"},
                              "html_url": "https://github.com/alice/app/pull/7",
                              "state": "open",
                              "draft": false,
                              "mergeable": $mergeable,
                              "mergeable_state": "$mergeableState"
                            }
                            """.trimIndent(),
                        )
                    request.method == "GET" && path.contains("/check-suites") -> MockResponse()
                        .setResponseCode(200)
                        .setBody(
                            """
                            {
                              "check_suites": [
                                {"id": 1, "app": {"name": "CI"}, "head_branch": "feat/fix", "head_sha": "$remoteHeadSha", "status": "completed", "conclusion": "$checkConclusion"}
                              ]
                            }
                            """.trimIndent(),
                        )
                    request.method == "PUT" && path == "/repos/alice/app/pulls/7/merge" -> MockResponse()
                        .setResponseCode(200)
                        .setBody("""{"merged": true, "sha": "sha-merged", "message": "Pull Request successfully merged"}""")
                    else -> MockResponse().setResponseCode(404)
                }
            }
        }

        // 1. Conflict blocks merge
        try {
            review.mergePullRequest(
                login = "alice",
                owner = "alice",
                repo = "app",
                prNumber = 7,
                expectedHeadSha = "sha-head-1",
                confirmation = ExplicitConfirmation(confirmed = true, boundSha = "sha-head-1"),
            )
            fail("Expected PolicyViolation on conflict")
        } catch (_: GitHubError.PolicyViolation) {
            // expected
        }

        // 2. Clean PR but failing check blocks merge
        mergeable = true
        mergeableState = "clean"
        try {
            review.mergePullRequest(
                login = "alice",
                owner = "alice",
                repo = "app",
                prNumber = 7,
                expectedHeadSha = "sha-head-1",
                confirmation = ExplicitConfirmation(confirmed = true, boundSha = "sha-head-1"),
            )
            fail("Expected PolicyViolation on failing check")
        } catch (_: GitHubError.PolicyViolation) {
            // expected
        }

        // 3. Mismatched boundSha in confirmation blocks merge
        checkConclusion = "success"
        try {
            review.mergePullRequest(
                login = "alice",
                owner = "alice",
                repo = "app",
                prNumber = 7,
                expectedHeadSha = "sha-head-1",
                confirmation = ExplicitConfirmation(confirmed = true, boundSha = "sha-wrong"),
            )
            fail("Expected PolicyViolation on mismatched boundSha")
        } catch (_: GitHubError.PolicyViolation) {
            // expected
        }

        // 4. All clear -> merge succeeds
        val result = review.mergePullRequest(
            login = "alice",
            owner = "alice",
            repo = "app",
            prNumber = 7,
            expectedHeadSha = "sha-head-1",
            confirmation = ExplicitConfirmation(confirmed = true, boundSha = "sha-head-1"),
        )
        assertTrue(result.merged)
        assertEquals("sha-merged", result.sha)
    }

    @Test
    fun a8g_releases_changelog_draftRelease_and_sha256Verification() = runBlocking {
        val alice = GitHubAccount(login = "alice", scopes = listOf("repo"))
        multiStore.addOrUpdateAccount(alice, "tok-alice")

        val draft = release.generateLocalChangelog(
            previousTag = "v1.0.0",
            targetRef = "v1.1.0",
            commits = listOf(GitHubCommitSummary("abcdef123456", "feat: add github central")),
            pullRequests = listOf(GitHubPullRequest(5, "Add Central", "", "feat/c", "main", "https://github.com/alice/app/pull/5", "closed")),
        )
        assertTrue(draft.markdown.contains("v1.0.0"))
        assertTrue(draft.markdown.contains("#5 Add Central"))
        assertEquals(1, draft.commitCount)

        val payloadBytes = "release-apk-binary".toByteArray(StandardCharsets.UTF_8)
        val expectedSha256 = GitHubReleaseService.sha256Hex(payloadBytes)

        server.dispatcher = object : Dispatcher() {
            override fun dispatch(request: RecordedRequest): MockResponse {
                val path = request.path.orEmpty()
                return when {
                    request.method == "GET" && path.startsWith("/repos/alice/app/tags") -> MockResponse()
                        .setResponseCode(200)
                        .setBody("[]")
                    request.method == "POST" && path == "/repos/alice/app/releases" -> MockResponse()
                        .setResponseCode(201)
                        .setBody(
                            """
                            {
                              "id": 99,
                              "tag_name": "v1.1.0",
                              "target_commitish": "sha-rel",
                              "name": "v1.1.0",
                              "body": "Notes",
                              "draft": true,
                              "prerelease": false,
                              "html_url": "https://github.com/alice/app/releases/tag/v1.1.0",
                              "assets": []
                            }
                            """.trimIndent(),
                        )
                    request.method == "GET" && path == "/assets/app.apk" -> MockResponse()
                        .setResponseCode(200)
                        .setBody("release-apk-binary")
                    else -> MockResponse().setResponseCode(404)
                }
            }
        }

        val created = release.createRelease(
            login = "alice",
            owner = "alice",
            repo = "app",
            tagName = "v1.1.0",
            targetCommitish = "sha-rel",
            name = "v1.1.0",
            body = draft.markdown,
            draft = true,
            confirmation = ExplicitConfirmation(confirmed = true),
        )
        assertTrue(created.draft)
        assertEquals("v1.1.0", created.tagName)

        val assetUrl = server.url("/assets/app.apk").toString()
        val downloaded = release.downloadAndVerifyArtifact("alice", assetUrl, expectedSha256)
        assertNotNull(downloaded)
        assertEquals(payloadBytes.size, downloaded.size)

        try {
            release.downloadAndVerifyArtifact("alice", assetUrl, "0000000000000000")
            fail("Expected PolicyViolation on SHA-256 mismatch")
        } catch (_: GitHubError.PolicyViolation) {
            // expected
        }
    }
}
