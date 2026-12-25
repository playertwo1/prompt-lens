package io.github.playertwo1.promptlens.github

import io.github.playertwo1.promptlens.project.FileChange
import io.github.playertwo1.promptlens.project.ProjectChangeset
import io.github.playertwo1.promptlens.project.sha256Hex
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeout
import okhttp3.OkHttpClient
import okhttp3.mockwebserver.Dispatcher
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import okhttp3.mockwebserver.RecordedRequest
import okhttp3.mockwebserver.SocketPolicy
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
import java.util.Base64
import java.util.Collections
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger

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
    fun `disconnect keeps the other account and restart finds the token by account id`() {
        val storage = InMemoryGitHubTokenStorage()
        val store = GitHubAccountStore(storage)
        val first = GitHubAccount(login = "um", id = 1L)
        val second = GitHubAccount(login = "dois", id = 2L)
        store.setConnected(first, "t1")
        store.setConnected(second, "t2")

        assertEquals("t2", GitHubAccountStore(storage).currentToken())

        store.disconnect()
        assertEquals(null, storage.loadToken(second.vaultKey))
        assertEquals(null, storage.loadAccount())
        assertEquals("t1", store.tokenFor(first.vaultKey))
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
        // 2. Get base commit tree SHA
        server.enqueue(MockResponse().setBody("""{"sha":"base_sha_123","tree":{"sha":"base_tree_123"}}"""))
        // 3. Create tree
        server.enqueue(MockResponse().setBody("""{"sha":"new_tree_456"}"""))
        // 4. Create atomic commit
        server.enqueue(MockResponse().setBody("""{"sha":"commit_sha_999"}"""))
        // 5. Create working branch pointing directly at new commit
        server.enqueue(MockResponse().setBody("""{"ref":"refs/heads/feat/a8b","object":{"sha":"commit_sha_999"}}"""))
        // 6. Create PR -> simulate SocketTimeoutException (no body / delayed)
        server.enqueue(MockResponse().setSocketPolicy(okhttp3.mockwebserver.SocketPolicy.NO_RESPONSE))
        // 7. Recovery: query open PRs -> finds the PR already created on remote!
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

    @Test
    fun `7_concurrent_selective_file_fetch_bounded_speedup_and_deterministic_order`() = runTest {
        val localServer = MockWebServer()
        localServer.start()
        try {
            val paths = listOf(
                "src/a/File1.kt",
                "src/a/File2.kt",
                "src/a/File3.kt",
                "src/a/File4.kt",
                "src/b/File5.kt",
                "src/b/File6.kt",
                "src/b/File7.kt",
                "src/b/File8.kt",
            )
            // Descending delays so later paths complete before earlier paths.
            val delaysByPath = paths.mapIndexed { index, path -> path to (120L - index * 15L) }.toMap()
            val inFlight = AtomicInteger(0)
            val maxInFlight = AtomicInteger(0)
            val fileRequestCount = AtomicInteger(0)

            localServer.dispatcher = object : Dispatcher() {
                override fun dispatch(request: RecordedRequest): MockResponse {
                    val reqPath = request.path.orEmpty()
                    return when {
                        reqPath.startsWith("/user/repos") -> MockResponse().setBody(
                            """[{"id":1,"name":"demo","full_name":"octocat/demo","default_branch":"main","private":false,"owner":{"login":"octocat"}}]""",
                        )
                        reqPath == "/user" -> MockResponse().setBody("""{"login":"octocat"}""")
                        reqPath.startsWith("/repos/octocat/demo/branches") -> MockResponse().setBody(
                            """[{"name":"main","commit":{"sha":"base_sha_123"},"protected":true}]""",
                        )
                        reqPath.startsWith("/repos/octocat/demo/git/trees/") -> MockResponse().setBody(
                            """{"tree":[{"path":"src/a/File1.kt","type":"blob","sha":"111","size":10}]}""",
                        )
                        reqPath.startsWith("/repos/octocat/demo/contents/") -> {
                            val relPath = reqPath.removePrefix("/repos/octocat/demo/contents/").substringBefore('?')
                            val active = inFlight.incrementAndGet()
                            maxInFlight.accumulateAndGet(active, ::maxOf)
                            fileRequestCount.incrementAndGet()
                            try {
                                Thread.sleep(delaysByPath[relPath] ?: 40L)
                            } finally {
                                inFlight.decrementAndGet()
                            }
                            val bodyText = "content-of-$relPath"
                            val encoded = Base64.getEncoder().encodeToString(bodyText.toByteArray(Charsets.UTF_8))
                            MockResponse().setBody("""{"content":"$encoded"}""")
                        }
                        else -> MockResponse().setResponseCode(404)
                    }
                }
            }

            val localClient = OkHttpClient.Builder()
                .readTimeout(2, TimeUnit.SECONDS)
                .connectTimeout(2, TimeUnit.SECONDS)
                .build()
            val baseUrl = localServer.url("/").toString().trimEnd('/')
            val localApi = OkHttpGitHubApiClient(client = localClient, apiBaseUrl = baseUrl, oauthBaseUrl = baseUrl)
            val localStore = GitHubAccountStore(InMemoryGitHubTokenStorage())
            val localCache = GitHubProjectCache(tempFolder.newFolder("github_cache_concurrent"))
            val localRepo = GitHubRepository(localStore, localApi, localCache)

            localRepo.connectWithPersonalToken("ghp_tok")
            localRepo.selectRepository(localStore.state.value.authorizedRepos.first())

            val pathsWithDuplicates = paths + listOf("src/a/File1.kt", "src/b/File5.kt")
            val startNanos = System.nanoTime()
            val ctx = localRepo.fetchSelectiveFiles(pathsWithDuplicates)
            val elapsedMs = TimeUnit.NANOSECONDS.toMillis(System.nanoTime() - startNanos)

            assertEquals("Duplicate paths must only be fetched once", paths.size, fileRequestCount.get())
            assertTrue("Expected concurrent in-flight fetches (>1), got ${maxInFlight.get()}", maxInFlight.get() >= 2)
            assertTrue(
                "Expected in-flight fetches <= ${GitHubRepository.DEFAULT_MAX_CONCURRENT_FETCHES}, got ${maxInFlight.get()}",
                maxInFlight.get() <= GitHubRepository.DEFAULT_MAX_CONCURRENT_FETCHES,
            )
            // Sequential sum of delays is 540ms; bounded parallel batches should complete well under that.
            assertTrue("Expected parallel speedup (< 480ms), took ${elapsedMs}ms", elapsedMs < 480L)
            assertEquals("cachedFiles must preserve paths.distinct() order", paths, ctx.cachedFiles.keys.toList())
            paths.forEach { path ->
                assertEquals("content-of-$path", ctx.cachedFiles[path])
                assertEquals("content-of-$path", localCache.readFile("octocat", "octocat", "demo", path))
            }
            assertFalse(localRepo.workspace.value.isLoading)
            assertNull(localRepo.workspace.value.lastError)

            // Verify custom maxConcurrentFetches bound (2) is strictly enforced.
            maxInFlight.set(0)
            fileRequestCount.set(0)
            val boundedRepo = GitHubRepository(
                accountStore = localStore,
                api = localApi,
                cache = localCache,
                maxConcurrentFetches = 2,
            )
            boundedRepo.selectRepository(localStore.state.value.authorizedRepos.first())
            boundedRepo.fetchSelectiveFiles(paths.take(4))
            assertEquals("Semaphore must bound in-flight requests to maxConcurrentFetches=2", 2, maxInFlight.get())
        } finally {
            localServer.shutdown()
        }
    }

    @Test
    fun `8_selective_file_fetch_runs_io_and_cache_writes_off_caller_thread`() = runTest {
        val callerDispatcher = Executors.newSingleThreadExecutor { r -> Thread(r, "test-caller-thread") }
            .asCoroutineDispatcher()
        val ioDispatcher = Executors.newFixedThreadPool(2) { r -> Thread(r, "test-io-worker") }
            .asCoroutineDispatcher()
        try {
            val recordedThreads = Collections.synchronizedList(mutableListOf<String>())
            val spyApi = object : GitHubApiClient by api {
                override suspend fun fetchFileContent(
                    token: String,
                    owner: String,
                    repo: String,
                    path: String,
                    ref: String,
                ): String {
                    recordedThreads.add(Thread.currentThread().name)
                    return "file:$path"
                }
            }
            val ioRepo = GitHubRepository(
                accountStore = accountStore,
                api = spyApi,
                cache = cache,
                ioDispatcher = ioDispatcher,
            )
            server.enqueue(MockResponse().setBody("""{"login":"octocat"}"""))
            server.enqueue(MockResponse().setBody("""[{"id":1,"name":"demo","full_name":"octocat/demo","default_branch":"main","private":false,"owner":{"login":"octocat"}}]"""))
            ioRepo.connectWithPersonalToken("ghp_tok")
            server.enqueue(MockResponse().setBody("""[{"name":"main","commit":{"sha":"base_sha_123"},"protected":true}]"""))
            server.enqueue(MockResponse().setBody("""{"tree":[{"path":"src/One.kt","type":"blob","sha":"111","size":10}]}"""))
            ioRepo.selectRepository(accountStore.state.value.authorizedRepos.first())

            val ctx = withContext(callerDispatcher) {
                ioRepo.fetchSelectiveFiles(listOf("src/One.kt", "src/Two.kt"))
            }

            assertEquals(2, recordedThreads.size)
            assertTrue(
                "Expected all file fetches and cache writes on ioDispatcher, got $recordedThreads",
                recordedThreads.all { it.startsWith("test-io-worker") },
            )
            assertTrue(recordedThreads.none { it == "test-caller-thread" })
            assertEquals("file:src/One.kt", cache.readFile("octocat", "octocat", "demo", "src/One.kt"))
            assertEquals("file:src/Two.kt", cache.readFile("octocat", "octocat", "demo", "src/Two.kt"))
            assertEquals(listOf("src/One.kt", "src/Two.kt"), ctx.cachedFiles.keys.toList())
        } finally {
            callerDispatcher.close()
            ioDispatcher.close()
        }
    }

    @Test
    fun `9_selective_file_fetch_cancels_siblings_on_429_and_401_without_mutating_cache_state`() = runTest {
        for (errorCode in listOf(429, 401)) {
            val localServer = MockWebServer()
            localServer.start()
            val releaseSlowRequests = CountDownLatch(1)
            try {
                val startedPaths = Collections.synchronizedList(mutableListOf<String>())
                localServer.dispatcher = object : Dispatcher() {
                    override fun dispatch(request: RecordedRequest): MockResponse {
                        val reqPath = request.path.orEmpty()
                        return when {
                            reqPath.startsWith("/user/repos") -> MockResponse().setBody(
                                """[{"id":1,"name":"demo","full_name":"octocat/demo","default_branch":"main","private":false,"owner":{"login":"octocat"}}]""",
                            )
                            reqPath == "/user" -> MockResponse().setBody("""{"login":"octocat"}""")
                            reqPath.startsWith("/repos/octocat/demo/branches") -> MockResponse().setBody(
                                """[{"name":"main","commit":{"sha":"base_sha_123"},"protected":true}]""",
                            )
                            reqPath.startsWith("/repos/octocat/demo/git/trees/") -> MockResponse().setBody(
                                """{"tree":[{"path":"src/Existing.kt","type":"blob","sha":"111","size":10}]}""",
                            )
                            reqPath.startsWith("/repos/octocat/demo/contents/src/Existing.kt") -> {
                                val encoded = Base64.getEncoder().encodeToString("existing".toByteArray(Charsets.UTF_8))
                                MockResponse().setBody("""{"content":"$encoded"}""")
                            }
                            reqPath.startsWith("/repos/octocat/demo/contents/src/Fail.kt") -> {
                                startedPaths.add("src/Fail.kt")
                                val resp = MockResponse().setResponseCode(errorCode).setBody("""{"message":"error $errorCode"}""")
                                if (errorCode == 429) resp.addHeader("Retry-After", "60")
                                resp
                            }
                            reqPath.startsWith("/repos/octocat/demo/contents/") -> {
                                val relPath = reqPath.removePrefix("/repos/octocat/demo/contents/").substringBefore('?')
                                startedPaths.add(relPath)
                                releaseSlowRequests.await(2, TimeUnit.SECONDS)
                                val encoded = Base64.getEncoder().encodeToString("slow-$relPath".toByteArray(Charsets.UTF_8))
                                MockResponse().setBody("""{"content":"$encoded"}""")
                            }
                            else -> MockResponse().setResponseCode(404)
                        }
                    }
                }

                val localClient = OkHttpClient.Builder()
                    .readTimeout(2, TimeUnit.SECONDS)
                    .connectTimeout(2, TimeUnit.SECONDS)
                    .build()
                val baseUrl = localServer.url("/").toString().trimEnd('/')
                val localApi = OkHttpGitHubApiClient(client = localClient, apiBaseUrl = baseUrl, oauthBaseUrl = baseUrl)
                val localStore = GitHubAccountStore(InMemoryGitHubTokenStorage())
                val localCache = GitHubProjectCache(tempFolder.newFolder("github_cache_err_$errorCode"))
                val localRepo = GitHubRepository(localStore, localApi, localCache, maxConcurrentFetches = 2)

                localRepo.connectWithPersonalToken("ghp_tok")
                localRepo.selectRepository(localStore.state.value.authorizedRepos.first())
                localRepo.fetchSelectiveFiles(listOf("src/Existing.kt"))

                val batch = listOf(
                    "src/Fail.kt",
                    "src/Slow1.kt",
                    "src/Slow2.kt",
                    "src/Slow3.kt",
                    "src/Slow4.kt",
                )
                val err = runCatching { localRepo.fetchSelectiveFiles(batch) }.exceptionOrNull()
                if (errorCode == 429) {
                    assertTrue("Expected RateLimited, got $err", err is GitHubError.RateLimited)
                } else {
                    assertTrue("Expected AccessRevoked, got $err", err is GitHubError.AccessRevoked)
                }

                assertTrue(
                    "Sibling fetches queued behind semaphore must be cancelled (started=$startedPaths)",
                    startedPaths.size < batch.size,
                )
                assertFalse(localRepo.workspace.value.isLoading)
                assertNotNull(localRepo.workspace.value.lastError)
                assertEquals(
                    mapOf("src/Existing.kt" to "existing"),
                    localRepo.workspace.value.activeContext?.cachedFiles,
                )
            } finally {
                releaseSlowRequests.countDown()
                localServer.shutdown()
            }
        }
    }

    @Test
    fun `10_selective_file_fetch_handles_empty_paths_cancellation_and_concurrent_disconnect`() = runTest {
        connectAndSelectRepo()
        val requestsBeforeEmpty = server.requestCount
        val emptyCtx = repo.fetchSelectiveFiles(emptyList())
        assertEquals(requestsBeforeEmpty, server.requestCount)
        assertEquals(emptyMap<String, String>(), emptyCtx.cachedFiles)
        assertFalse(repo.workspace.value.isLoading)

        // Coroutine cancellation resets isLoading without overwriting lastError
        val requestStarted = CountDownLatch(1)
        val allowResponse = CountDownLatch(1)
        val localServer = MockWebServer()
        localServer.start()
        try {
            localServer.dispatcher = object : Dispatcher() {
                override fun dispatch(request: RecordedRequest): MockResponse {
                    val reqPath = request.path.orEmpty()
                    return when {
                        reqPath.startsWith("/user/repos") -> MockResponse().setBody(
                            """[{"id":1,"name":"demo","full_name":"octocat/demo","default_branch":"main","private":false,"owner":{"login":"octocat"}}]""",
                        )
                        reqPath == "/user" -> MockResponse().setBody("""{"login":"octocat"}""")
                        reqPath.startsWith("/repos/octocat/demo/branches") -> MockResponse().setBody(
                            """[{"name":"main","commit":{"sha":"base_sha_123"},"protected":true}]""",
                        )
                        reqPath.startsWith("/repos/octocat/demo/git/trees/") -> MockResponse().setBody(
                            """{"tree":[{"path":"src/Main.kt","type":"blob","sha":"111","size":10}]}""",
                        )
                        reqPath.startsWith("/repos/octocat/demo/contents/") -> {
                            requestStarted.countDown()
                            allowResponse.await(2, TimeUnit.SECONDS)
                            val encoded = Base64.getEncoder().encodeToString("ok".toByteArray(Charsets.UTF_8))
                            MockResponse().setBody("""{"content":"$encoded"}""")
                        }
                        else -> MockResponse().setResponseCode(404)
                    }
                }
            }

            val localClient = OkHttpClient.Builder()
                .readTimeout(2, TimeUnit.SECONDS)
                .connectTimeout(2, TimeUnit.SECONDS)
                .build()
            val baseUrl = localServer.url("/").toString().trimEnd('/')
            val localApi = OkHttpGitHubApiClient(client = localClient, apiBaseUrl = baseUrl, oauthBaseUrl = baseUrl)
            val localStore = GitHubAccountStore(InMemoryGitHubTokenStorage())
            val localCache = GitHubProjectCache(tempFolder.newFolder("github_cache_cancel"))
            val localRepo = GitHubRepository(localStore, localApi, localCache)

            localRepo.connectWithPersonalToken("ghp_tok")
            localRepo.selectRepository(localStore.state.value.authorizedRepos.first())

            val job = launch(Dispatchers.Default) {
                localRepo.fetchSelectiveFiles(listOf("src/Main.kt"))
            }
            assertTrue("Expected fetch request to start", requestStarted.await(2, TimeUnit.SECONDS))
            job.cancel()
            allowResponse.countDown()
            job.join()

            assertFalse(localRepo.workspace.value.isLoading)
            assertNull("Cancellation must not overwrite lastError", localRepo.workspace.value.lastError)
            assertEquals(emptyMap<String, String>(), localRepo.workspace.value.activeContext?.cachedFiles)

            // Concurrent disconnect must not commit stale context
            val disconnectStarted = CountDownLatch(1)
            val releaseAfterDisconnect = CountDownLatch(1)
            localServer.dispatcher = object : Dispatcher() {
                override fun dispatch(request: RecordedRequest): MockResponse {
                    disconnectStarted.countDown()
                    releaseAfterDisconnect.await(2, TimeUnit.SECONDS)
                    val encoded = Base64.getEncoder().encodeToString("stale".toByteArray(Charsets.UTF_8))
                    return MockResponse().setBody("""{"content":"$encoded"}""")
                }
            }
            var disconnectError: Throwable? = null
            val disconnectJob = launch(Dispatchers.Default) {
                disconnectError = runCatching {
                    localRepo.fetchSelectiveFiles(listOf("src/Main.kt"))
                }.exceptionOrNull()
            }
            assertTrue("Expected fetch request to start", disconnectStarted.await(2, TimeUnit.SECONDS))
            localRepo.disconnect()
            releaseAfterDisconnect.countDown()
            disconnectJob.join()

            assertTrue(
                "Expected AccessRevoked or CancellationException after disconnect, got $disconnectError",
                disconnectError is GitHubError.AccessRevoked || disconnectError is kotlinx.coroutines.CancellationException,
            )
            assertNull("Stale activeContext must not be committed after disconnect", localRepo.workspace.value.activeContext)
            assertFalse(localRepo.workspace.value.isLoading)
        } finally {
            allowResponse.countDown()
            localServer.shutdown()
        }
    }

    @Test
    fun `11_device_flow_handles_authorization_pending_slow_down_backoff_and_connects`() = runTest {
        var fakeNow = 1_000_000L
        val recordedDelays = mutableListOf<Long>()
        val deviceRepo = GitHubRepository(
            accountStore = accountStore,
            api = api,
            cache = cache,
            oauthClientId = "Iv1.testclientid",
            nowMillis = { fakeNow },
            delayMillis = { ms ->
                recordedDelays.add(ms)
                fakeNow += ms
            },
        )

        // 1. Device code request
        server.enqueue(
            MockResponse().setBody(
                """{"device_code":"dev_secret_code_123","user_code":"ABCD-1234","verification_uri":"https://github.com/login/device","expires_in":900,"interval":5}""",
            ),
        )
        // 2. Poll 1: authorization_pending
        server.enqueue(MockResponse().setBody("""{"error":"authorization_pending"}"""))
        // 3. Poll 2: slow_down without interval (+5s -> 10s)
        server.enqueue(MockResponse().setBody("""{"error":"slow_down"}"""))
        // 4. Poll 3: slow_down with server interval=20 (-> 20s)
        server.enqueue(MockResponse().setBody("""{"error":"slow_down","interval":20}"""))
        // 5. Poll 4: authorized
        server.enqueue(MockResponse().setBody("""{"access_token":"gho_oauth_token_secret"}"""))
        // 6. Fetch user & repos
        server.enqueue(
            MockResponse()
                .setBody("""{"login":"octocat","name":"The Octocat"}""")
                .addHeader("X-OAuth-Scopes", "repo, read:user"),
        )
        server.enqueue(
            MockResponse().setBody(
                """[{"id":1,"name":"demo","full_name":"octocat/demo","default_branch":"main","private":false,"owner":{"login":"octocat"},"permissions":{"pull":true,"push":true}}]""",
            ),
        )

        var capturedPrompt: GitHubDeviceCodePrompt? = null
        val account = deviceRepo.signInWithDeviceFlow { prompt ->
            capturedPrompt = prompt
            assertEquals(prompt, accountStore.state.value.deviceCodePrompt)
        }

        assertNotNull(capturedPrompt)
        assertEquals("ABCD-1234", capturedPrompt?.userCode)
        assertEquals("https://github.com/login/device", capturedPrompt?.verificationUri)
        assertFalse("deviceCode must be masked in toString()", capturedPrompt.toString().contains("dev_secret_code_123"))

        assertEquals(listOf(5_000L, 5_000L, 10_000L, 20_000L), recordedDelays)
        assertEquals("octocat", account.login)
        assertEquals(GitHubAuthMethod.OAUTH_DEVICE_FLOW, account.authMethod)
        assertEquals("gho_oauth_token_secret", accountStore.currentToken())
        assertTrue(accountStore.state.value.isConnected)
        assertNull(accountStore.state.value.deviceCodePrompt)
        assertFalse(accountStore.state.value.isConnecting)
        assertNull(accountStore.state.value.lastError)
        assertNull(accountStore.state.value.deviceFlowError)
        assertEquals(1, accountStore.state.value.authorizedRepos.size)
    }

    @Test
    fun `12_device_flow_stops_on_expired_token_and_local_expiry`() = runTest {
        var fakeNow = 2_000_000L
        val recordedDelays = mutableListOf<Long>()
        val deviceRepo = GitHubRepository(
            accountStore = accountStore,
            api = api,
            cache = cache,
            oauthClientId = "Iv1.testclientid",
            nowMillis = { fakeNow },
            delayMillis = { ms ->
                recordedDelays.add(ms)
                fakeNow += ms
            },
        )

        // Case A: server returns expired_token
        server.enqueue(
            MockResponse().setBody(
                """{"device_code":"dev_expired_1","user_code":"EXP1-1111","verification_uri":"https://github.com/login/device","expires_in":900,"interval":5}""",
            ),
        )
        server.enqueue(MockResponse().setBody("""{"error":"expired_token"}"""))

        val serverExpiredErr = runCatching { deviceRepo.signInWithDeviceFlow() }.exceptionOrNull()
        assertTrue("Expected DeviceFlowExpired, got $serverExpiredErr", serverExpiredErr is GitHubError.DeviceFlowExpired)
        assertNull(accountStore.state.value.deviceCodePrompt)
        assertFalse(accountStore.state.value.isConnecting)
        assertFalse(accountStore.state.value.isConnected)
        assertEquals(GitHubDeviceFlowError.EXPIRED, accountStore.state.value.deviceFlowError)
        assertNotNull(accountStore.state.value.lastError)

        // Case B: local deadline reached at expiresInSeconds=10 with interval=5
        recordedDelays.clear()
        val requestCountBefore = server.requestCount
        server.enqueue(
            MockResponse().setBody(
                """{"device_code":"dev_expired_2","user_code":"EXP2-2222","verification_uri":"https://github.com/login/device","expires_in":10,"interval":5}""",
            ),
        )
        server.enqueue(MockResponse().setBody("""{"error":"authorization_pending"}"""))

        val localExpiredErr = runCatching { deviceRepo.signInWithDeviceFlow() }.exceptionOrNull()
        assertTrue("Expected DeviceFlowExpired on local deadline, got $localExpiredErr", localExpiredErr is GitHubError.DeviceFlowExpired)
        assertEquals(listOf(5_000L, 5_000L), recordedDelays)
        // Only 2 HTTP requests made (device code + 1 poll at t=5s; stopped at t=10s without polling again)
        assertEquals(requestCountBefore + 2, server.requestCount)
        assertNull(accountStore.state.value.deviceCodePrompt)
        assertEquals(GitHubDeviceFlowError.EXPIRED, accountStore.state.value.deviceFlowError)
    }

    @Test
    fun `device_flow_survives_losing_the_network_while_the_person_is_in_the_browser`() = runTest {
        var fakeNow = 2_500_000L
        val deviceRepo = GitHubRepository(
            accountStore = accountStore,
            api = api,
            cache = cache,
            oauthClientId = "Iv1.testclientid",
            nowMillis = { fakeNow },
            delayMillis = { ms -> fakeNow += ms },
        )
        val device = MockResponse().setBody(
            """{"device_code":"dev_offline","user_code":"OFFL-1234","verification_uri":"https://github.com/login/device","expires_in":900,"interval":5}""",
        )
        server.enqueue(device)
        // A conexão cai sem resposta, como quando o Android corta a rede do app em segundo plano.
        repeat(2) { server.enqueue(MockResponse().setSocketPolicy(SocketPolicy.DISCONNECT_AFTER_REQUEST)) }
        server.enqueue(MockResponse().setBody("""{"access_token":"gho_after_offline"}"""))
        server.enqueue(MockResponse().setBody("""{"login":"octocat"}""").addHeader("X-OAuth-Scopes", "repo, read:user"))
        server.enqueue(MockResponse().setBody("[]"))

        assertEquals("octocat", deviceRepo.signInWithDeviceFlow().login)
        assertEquals("gho_after_offline", accountStore.currentToken())

        // Resposta de erro do próprio GitHub não é falta de rede: continua encerrando.
        assertTrue(GitHubError.ApiFailure(0, "Unable to resolve host").isConnectionFailure)
        assertFalse(GitHubError.ApiFailure(500, "server").isConnectionFailure)
    }

    @Test
    fun `13_device_flow_stops_on_access_denied`() = runTest {
        var fakeNow = 3_000_000L
        val deviceRepo = GitHubRepository(
            accountStore = accountStore,
            api = api,
            cache = cache,
            oauthClientId = "Iv1.testclientid",
            nowMillis = { fakeNow },
            delayMillis = { ms -> fakeNow += ms },
        )

        server.enqueue(
            MockResponse().setBody(
                """{"device_code":"dev_denied_1","user_code":"DENY-9999","verification_uri":"https://github.com/login/device","expires_in":900,"interval":5}""",
            ),
        )
        server.enqueue(MockResponse().setBody("""{"error":"access_denied"}"""))

        val deniedErr = runCatching { deviceRepo.signInWithDeviceFlow() }.exceptionOrNull()
        assertTrue("Expected DeviceFlowDenied, got $deniedErr", deniedErr is GitHubError.DeviceFlowDenied)
        assertNull(accountStore.state.value.deviceCodePrompt)
        assertFalse(accountStore.state.value.isConnecting)
        assertFalse(accountStore.state.value.isConnected)
        assertEquals(GitHubDeviceFlowError.DENIED, accountStore.state.value.deviceFlowError)
        assertNotNull(accountStore.state.value.lastError)
        assertFalse(accountStore.state.value.lastError.orEmpty().contains("dev_denied_1"))
    }

    @Test
    fun `14_device_flow_cancellation_via_disconnect_cancels_job_and_ignores_late_response`() = runTest {
        val pollStarted = CountDownLatch(1)
        val releaseLateResponse = CountDownLatch(1)
        val localServer = MockWebServer()
        localServer.start()
        try {
            localServer.dispatcher = object : Dispatcher() {
                override fun dispatch(request: RecordedRequest): MockResponse {
                    val reqPath = request.path.orEmpty()
                    return when {
                        reqPath == "/login/device/code" -> MockResponse().setBody(
                            """{"device_code":"dev_cancel_1","user_code":"CANC-0001","verification_uri":"https://github.com/login/device","expires_in":900,"interval":1}""",
                        )
                        reqPath == "/login/oauth/access_token" -> {
                            pollStarted.countDown()
                            releaseLateResponse.await(2, TimeUnit.SECONDS)
                            MockResponse().setBody("""{"access_token":"gho_late_token_should_be_ignored"}""")
                        }
                        else -> MockResponse().setResponseCode(404)
                    }
                }
            }

            val localClient = OkHttpClient.Builder()
                .readTimeout(2, TimeUnit.SECONDS)
                .connectTimeout(2, TimeUnit.SECONDS)
                .build()
            val baseUrl = localServer.url("/").toString().trimEnd('/')
            val localApi = OkHttpGitHubApiClient(client = localClient, apiBaseUrl = baseUrl, oauthBaseUrl = baseUrl)
            val localStore = GitHubAccountStore(InMemoryGitHubTokenStorage())
            val localCache = GitHubProjectCache(tempFolder.newFolder("github_cache_device_cancel"))
            val localRepo = GitHubRepository(
                accountStore = localStore,
                api = localApi,
                cache = localCache,
                oauthClientId = "Iv1.testclientid",
                delayMillis = { /* immediately enter poll */ },
            )

            val job = launch(Dispatchers.Default) {
                localRepo.signInWithDeviceFlow()
            }

            assertTrue("Expected device flow poll request to start", pollStarted.await(2, TimeUnit.SECONDS))
            assertNotNull("Prompt should be visible before disconnect", localStore.state.value.deviceCodePrompt)

            localRepo.disconnect()
            releaseLateResponse.countDown()
            job.join()

            assertTrue("Polling job must be cancelled by disconnect()", job.isCancelled)
            assertFalse("Late response must not connect account", localStore.state.value.isConnected)
            assertNull("deviceCodePrompt must be cleared on disconnect", localStore.state.value.deviceCodePrompt)
            assertFalse(localStore.state.value.isConnecting)
            assertNull("Cancellation must not leave an error", localStore.state.value.lastError)
            assertNull("Late access token must not be persisted", localStore.currentToken())
        } finally {
            releaseLateResponse.countDown()
            localServer.shutdown()
        }
    }

    @Test
    fun `15_multi_file_publish_timeout_on_second_file_retries_instead_of_skipping`() = runTest {
        connectAndSelectRepo()

        val firstOld = "fun first() {}"
        val firstNew = "fun first() { println(1) }"
        val secondOld = "fun second() {}"
        val secondNew = "fun second() { println(2) }"
        val multiChangeset = ProjectChangeset(
            id = "cs-multi",
            projectId = "octocat/demo",
            sessionId = "sess-multi",
            changes = listOf(
                FileChange(
                    relativePath = "src/First.kt",
                    originalContent = firstOld,
                    newContent = firstNew,
                    originalHash = sha256Hex(firstOld),
                    rationale = "First file",
                    selected = true,
                    rejected = false,
                ),
                FileChange(
                    relativePath = "src/Second.kt",
                    originalContent = secondOld,
                    newContent = secondNew,
                    originalHash = sha256Hex(secondOld),
                    rationale = "Second file",
                    selected = true,
                    rejected = false,
                ),
            ),
        )

        val proposal = repo.prepareCommitProposal(
            changeset = multiChangeset,
            workingBranch = "promptlens/multi-timeout",
            commitMessage = "Multi-file commit",
        )

        // 1. Revalidate base branch HEAD
        server.enqueue(MockResponse().setBody("""{"object":{"sha":"base_sha_123"}}"""))
        // 2. Get base commit tree SHA
        server.enqueue(MockResponse().setBody("""{"sha":"base_sha_123","tree":{"sha":"base_tree_123"}}"""))
        // 3. Create atomic tree containing both files
        server.enqueue(MockResponse().setBody("""{"sha":"tree_sha_multi"}"""))
        // 4. Create atomic commit
        server.enqueue(MockResponse().setBody("""{"sha":"commit_sha_file2"}"""))
        // 5. Create working branch times out
        server.enqueue(MockResponse().setSocketPolicy(okhttp3.mockwebserver.SocketPolicy.NO_RESPONSE))
        // 6. Recovery checks workingBranch HEAD -> 404 (not created yet)
        server.enqueue(MockResponse().setResponseCode(404))
        // 7. Retry createBranch -> succeeds
        server.enqueue(MockResponse().setResponseCode(201).setBody("""{"ref":"refs/heads/promptlens/multi-timeout"}"""))

        val result = repo.approveAndPublishProposal(approvedPushHash = proposal.pushApprovalBindingHash)
        assertEquals("commit_sha_file2", result.commitSha)
    }

    @Test
    fun `16_account_store_restores_persisted_account_on_restart_and_clears_on_disconnect`() = runTest {
        val sharedStorage = InMemoryGitHubTokenStorage()
        val firstStore = GitHubAccountStore(sharedStorage)
        val account = GitHubAccount(
            login = "octocat",
            name = "The Octocat",
            scopes = listOf("repo", "read:user"),
            authMethod = GitHubAuthMethod.PERSONAL_ACCESS_TOKEN,
        )
        firstStore.setConnected(account, "ghp_persisted_token")

        val restoredStore = GitHubAccountStore(sharedStorage)
        assertTrue(restoredStore.state.value.isConnected)
        assertEquals("octocat", restoredStore.state.value.account?.login)
        assertEquals("ghp_persisted_token", restoredStore.currentToken())

        restoredStore.disconnect()
        val afterDisconnectStore = GitHubAccountStore(sharedStorage)
        assertFalse(afterDisconnectStore.state.value.isConnected)
        assertNull(afterDisconnectStore.currentToken())
    }

    @Test
    fun `17_pat_signin_disconnect_race_cancels_job_and_does_not_reconnect`() = runTest {
        val fetchStarted = CountDownLatch(1)
        val releaseResponse = CountDownLatch(1)
        val localServer = MockWebServer()
        localServer.start()
        try {
            localServer.dispatcher = object : Dispatcher() {
                override fun dispatch(request: RecordedRequest): MockResponse {
                    fetchStarted.countDown()
                    releaseResponse.await(2, TimeUnit.SECONDS)
                    return MockResponse().setBody("""{"login":"octocat"}""")
                }
            }
            val localClient = OkHttpClient.Builder()
                .readTimeout(2, TimeUnit.SECONDS)
                .connectTimeout(2, TimeUnit.SECONDS)
                .build()
            val baseUrl = localServer.url("/").toString().trimEnd('/')
            val localApi = OkHttpGitHubApiClient(client = localClient, apiBaseUrl = baseUrl, oauthBaseUrl = baseUrl)
            val localStore = GitHubAccountStore(InMemoryGitHubTokenStorage())
            val localCache = GitHubProjectCache(tempFolder.newFolder("github_cache_pat_cancel"))
            val localRepo = GitHubRepository(localStore, localApi, localCache)

            val job = launch(Dispatchers.Default) {
                localRepo.connectWithPersonalToken("ghp_secret_pat_value")
            }
            assertTrue(fetchStarted.await(2, TimeUnit.SECONDS))
            localRepo.disconnect()
            releaseResponse.countDown()
            job.join()

            assertTrue("In-flight PAT job must be cancelled", job.isCancelled)
            assertFalse("Disconnected store must remain disconnected", localStore.state.value.isConnected)
            assertNull(localStore.currentToken())
        } finally {
            releaseResponse.countDown()
            localServer.shutdown()
        }
    }

    @Test
    fun `17b_pat_signin_disconnect_after_http_response_blocks_setConnected_and_token_persistence`() = runTest {
        server.enqueue(MockResponse().setBody("""{"login":"octocat"}"""))
        server.enqueue(
            MockResponse().setBody(
                """[{"id":1,"name":"demo","full_name":"octocat/demo","default_branch":"main","private":false,"owner":{"login":"octocat"}}]""",
            ),
        )

        val sharedStorage = InMemoryGitHubTokenStorage()
        val localStore = GitHubAccountStore(sharedStorage)
        val localCache = GitHubProjectCache(tempFolder.newFolder("github_cache_pat_post_response_race"))
        lateinit var localRepo: GitHubRepository
        val interceptingApi = object : GitHubApiClient by api {
            override suspend fun fetchRepositories(token: String): List<GitHubRepoSummary> {
                val repos = api.fetchRepositories(token)
                // Simulate disconnect firing after the HTTP response returns and before setConnected runs.
                localRepo.disconnect()
                return repos
            }
        }
        localRepo = GitHubRepository(localStore, interceptingApi, localCache)

        val err = runCatching {
            localRepo.connectWithPersonalToken("ghp_late_pat_token")
        }.exceptionOrNull()

        assertTrue("Expected CancellationException, got $err", err is kotlinx.coroutines.CancellationException)
        assertFalse("Store must stay disconnected", localStore.state.value.isConnected)
        assertNull("Current token must remain null", localStore.currentToken())
        assertNull("Account storage must stay empty", sharedStorage.loadAccount())
        assertNull("Token storage must stay empty", sharedStorage.loadToken("octocat"))
        assertEquals("Workspace must stay cleared", GitHubWorkspaceState(), localRepo.workspace.value)

        val restartedStore = GitHubAccountStore(sharedStorage)
        assertFalse("New GitHubAccountStore instance must remain disconnected", restartedStore.state.value.isConnected)
        assertNull("New GitHubAccountStore instance must have no token", restartedStore.currentToken())
    }

    @Test
    fun `17c_device_flow_disconnect_after_http_response_blocks_setConnected_and_token_persistence`() = runTest {
        // Case 1: pollDeviceFlowOnce
        server.enqueue(MockResponse().setBody("""{"access_token":"gho_poll_late_token","scope":"repo,read:user"}"""))
        server.enqueue(MockResponse().setBody("""{"login":"octocat"}"""))
        server.enqueue(
            MockResponse().setBody(
                """[{"id":1,"name":"demo","full_name":"octocat/demo","default_branch":"main","private":false,"owner":{"login":"octocat"}}]""",
            ),
        )

        val pollStorage = InMemoryGitHubTokenStorage()
        val pollStore = GitHubAccountStore(pollStorage)
        val pollCache = GitHubProjectCache(tempFolder.newFolder("github_cache_poll_post_response_race"))
        lateinit var pollRepo: GitHubRepository
        val pollApi = object : GitHubApiClient by api {
            override suspend fun fetchRepositories(token: String): List<GitHubRepoSummary> {
                val repos = api.fetchRepositories(token)
                pollRepo.disconnect()
                return repos
            }
        }
        pollRepo = GitHubRepository(
            accountStore = pollStore,
            api = pollApi,
            cache = pollCache,
            oauthClientId = "Iv1.testclientid",
        )

        val pollErr = runCatching {
            pollRepo.pollDeviceFlowOnce(deviceCode = "dev_code_1")
        }.exceptionOrNull()

        assertTrue("Expected CancellationException for pollDeviceFlowOnce, got $pollErr", pollErr is kotlinx.coroutines.CancellationException)
        assertFalse(pollStore.state.value.isConnected)
        assertNull(pollStorage.loadAccount())
        assertNull(pollStorage.loadToken("octocat"))
        assertFalse(GitHubAccountStore(pollStorage).state.value.isConnected)
        assertEquals(GitHubWorkspaceState(), pollRepo.workspace.value)

        // Case 2: awaitDeviceFlowAuthorization
        server.enqueue(MockResponse().setBody("""{"access_token":"gho_await_late_token","scope":"repo,read:user"}"""))
        server.enqueue(MockResponse().setBody("""{"login":"octocat"}"""))
        server.enqueue(
            MockResponse().setBody(
                """[{"id":1,"name":"demo","full_name":"octocat/demo","default_branch":"main","private":false,"owner":{"login":"octocat"}}]""",
            ),
        )

        val awaitStorage = InMemoryGitHubTokenStorage()
        val awaitStore = GitHubAccountStore(awaitStorage)
        val awaitCache = GitHubProjectCache(tempFolder.newFolder("github_cache_await_post_response_race"))
        lateinit var awaitRepo: GitHubRepository
        val awaitApi = object : GitHubApiClient by api {
            override suspend fun fetchRepositories(token: String): List<GitHubRepoSummary> {
                val repos = api.fetchRepositories(token)
                awaitRepo.disconnect()
                return repos
            }
        }
        awaitRepo = GitHubRepository(
            accountStore = awaitStore,
            api = awaitApi,
            cache = awaitCache,
            oauthClientId = "Iv1.testclientid",
            delayMillis = {},
        )

        val prompt = GitHubDeviceCodePrompt(
            deviceCode = "dev_code_2",
            userCode = "ABCD-1234",
            verificationUri = "https://github.com/login/device",
            expiresInSeconds = 60,
            intervalSeconds = 1,
        )
        val awaitErr = runCatching {
            awaitRepo.awaitDeviceFlowAuthorization(prompt)
        }.exceptionOrNull()

        assertTrue("Expected CancellationException for awaitDeviceFlowAuthorization, got $awaitErr", awaitErr is kotlinx.coroutines.CancellationException)
        assertFalse(awaitStore.state.value.isConnected)
        assertNull(awaitStorage.loadAccount())
        assertNull(awaitStorage.loadToken("octocat"))
        assertFalse(GitHubAccountStore(awaitStorage).state.value.isConnected)
        assertEquals(GitHubWorkspaceState(), awaitRepo.workspace.value)
    }

    @Test
    fun `17d_disconnect_after_http_response_blocks_repo_refresh_and_workspace_updates`() = runTest {
        val sampleRepo = GitHubRepoSummary(
            id = 1L,
            owner = "octocat",
            name = "demo",
            fullName = "octocat/demo",
            defaultBranch = "main",
            isPrivate = false,
        )
        val sampleBranch = GitHubBranch(name = "main", headSha = "base_sha_123", isProtected = true)

        // 1. refreshRepositories: disconnect after fetchRepositories returns and before updateAuthorizedRepos runs
        server.enqueue(
            MockResponse().setBody(
                """[{"id":1,"name":"demo","full_name":"octocat/demo","default_branch":"main","private":false,"owner":{"login":"octocat"}}]""",
            ),
        )
        val refreshStorage = InMemoryGitHubTokenStorage()
        val refreshStore = GitHubAccountStore(refreshStorage)
        refreshStore.setConnected(GitHubAccount(login = "octocat", scopes = listOf("repo")), "ghp_refresh_tok")
        lateinit var refreshRepo: GitHubRepository
        val refreshApi = object : GitHubApiClient by api {
            override suspend fun fetchRepositories(token: String): List<GitHubRepoSummary> {
                val repos = api.fetchRepositories(token)
                refreshRepo.disconnect()
                return repos
            }
        }
        refreshRepo = GitHubRepository(
            refreshStore,
            refreshApi,
            GitHubProjectCache(tempFolder.newFolder("github_cache_refresh_post_response_race")),
        )

        val refreshErr = runCatching { refreshRepo.refreshRepositories() }.exceptionOrNull()
        assertTrue("Expected CancellationException, got $refreshErr", refreshErr is kotlinx.coroutines.CancellationException)
        assertFalse(refreshStore.state.value.isConnected)
        assertTrue("authorizedRepos must stay empty after disconnect", refreshStore.state.value.authorizedRepos.isEmpty())
        assertNull(refreshStorage.loadAccount())
        assertNull(refreshStorage.loadToken("octocat"))
        assertFalse(GitHubAccountStore(refreshStorage).state.value.isConnected)
        assertEquals(GitHubWorkspaceState(), refreshRepo.workspace.value)

        // 2. selectRepository: disconnect after fetchBranches returns and before _workspace.update runs
        server.enqueue(MockResponse().setBody("""[{"name":"main","commit":{"sha":"base_sha_123"},"protected":true}]"""))
        val selectStorage = InMemoryGitHubTokenStorage()
        val selectStore = GitHubAccountStore(selectStorage)
        selectStore.setConnected(GitHubAccount(login = "octocat", scopes = listOf("repo")), "ghp_select_tok")
        lateinit var selectRepo: GitHubRepository
        val selectApi = object : GitHubApiClient by api {
            override suspend fun fetchBranches(token: String, owner: String, repo: String): List<GitHubBranch> {
                val branches = api.fetchBranches(token, owner, repo)
                selectRepo.disconnect()
                return branches
            }
        }
        selectRepo = GitHubRepository(
            selectStore,
            selectApi,
            GitHubProjectCache(tempFolder.newFolder("github_cache_select_post_response_race")),
        )

        val selectErr = runCatching { selectRepo.selectRepository(sampleRepo) }.exceptionOrNull()
        assertTrue("Expected CancellationException, got $selectErr", selectErr is kotlinx.coroutines.CancellationException)
        assertFalse(selectStore.state.value.isConnected)
        assertNull(selectStorage.loadAccount())
        assertNull(selectStorage.loadToken("octocat"))
        assertFalse(GitHubAccountStore(selectStorage).state.value.isConnected)
        assertEquals("Workspace must stay cleared after selectRepository race", GitHubWorkspaceState(), selectRepo.workspace.value)

        // 3. loadBranchTree: disconnect after fetchTree returns and before _workspace.update runs
        server.enqueue(MockResponse().setBody("""{"tree":[{"path":"src/Main.kt","type":"blob","sha":"111","size":10}]}"""))
        val treeStorage = InMemoryGitHubTokenStorage()
        val treeStore = GitHubAccountStore(treeStorage)
        treeStore.setConnected(GitHubAccount(login = "octocat", scopes = listOf("repo")), "ghp_tree_tok")
        lateinit var treeRepo: GitHubRepository
        val treeApi = object : GitHubApiClient by api {
            override suspend fun fetchTree(token: String, owner: String, repo: String, sha: String): List<GitHubTreeEntry> {
                val entries = api.fetchTree(token, owner, repo, sha)
                treeRepo.disconnect()
                return entries
            }
        }
        treeRepo = GitHubRepository(
            treeStore,
            treeApi,
            GitHubProjectCache(tempFolder.newFolder("github_cache_tree_post_response_race")),
        )

        val treeErr = runCatching { treeRepo.loadBranchTree(sampleRepo, sampleBranch) }.exceptionOrNull()
        assertTrue("Expected CancellationException, got $treeErr", treeErr is kotlinx.coroutines.CancellationException)
        assertFalse(treeStore.state.value.isConnected)
        assertNull(treeStorage.loadAccount())
        assertNull(treeStorage.loadToken("octocat"))
        assertFalse(GitHubAccountStore(treeStorage).state.value.isConnected)
        assertEquals("Workspace must stay cleared after loadBranchTree race", GitHubWorkspaceState(), treeRepo.workspace.value)
    }

    @Test
    fun `17e_account_store_rejects_stale_epoch_mutations_and_cancels_stale_pending_job`() = runTest {
        val sharedStorage = InMemoryGitHubTokenStorage()
        val store = GitHubAccountStore(sharedStorage)
        val staleEpoch = store.currentEpoch()
        val account = GitHubAccount(login = "octocat", scopes = listOf("repo"))
        val sampleRepo = GitHubRepoSummary(1L, "octocat", "demo", "octocat/demo", "main", false)
        val prompt = GitHubDeviceCodePrompt("dev", "CODE", "https://github.com/login/device", 60, 5)

        var cleanupRan = false
        store.disconnect { cleanupRan = true }
        assertTrue("Disconnect cleanup callback must run", cleanupRan)

        assertFalse(store.setConnected(account, "ghp_stale", listOf(sampleRepo), expectedEpoch = staleEpoch))
        assertFalse(store.updateAuthorizedRepos(listOf(sampleRepo), expectedEpoch = staleEpoch))
        assertFalse(store.setConnecting(true, expectedEpoch = staleEpoch))
        assertFalse(store.setDeviceCodePrompt(prompt, expectedEpoch = staleEpoch))
        assertFalse(store.setRefreshingRepos(true, expectedEpoch = staleEpoch))
        assertFalse(store.setError("stale error", expectedEpoch = staleEpoch))
        assertFalse(store.setDeviceFlowError(GitHubDeviceFlowError.EXPIRED, "stale", expectedEpoch = staleEpoch))

        var blockRan = false
        assertFalse(store.runIfEpochValid(staleEpoch) { blockRan = true })
        assertFalse(blockRan)

        val staleJob = kotlinx.coroutines.Job()
        assertFalse(store.registerPendingJob(staleJob, expectedEpoch = staleEpoch))
        assertTrue("Stale job must be cancelled immediately", staleJob.isCancelled)
        assertEquals("Stale job must not leak in pendingJobs", 0, store.pendingJobCount())

        assertFalse(store.state.value.isConnected)
        assertNull(sharedStorage.loadAccount())
        assertNull(sharedStorage.loadToken("octocat"))
        assertFalse(GitHubAccountStore(sharedStorage).state.value.isConnected)
    }

    @Test
    fun `18_download_bytes_rejects_untrusted_host_and_insecure_http_scheme`() = runTest {
        val untrustedErr = runCatching {
            api.downloadBytes("ghp_secret_token", "https://evil.example.com/artifact.zip")
        }.exceptionOrNull()
        assertTrue("Expected PolicyViolation for untrusted host, got $untrustedErr", untrustedErr is GitHubError.PolicyViolation)

        val insecureErr = runCatching {
            api.downloadBytes("ghp_secret_token", "http://github.com/octocat/demo/releases/download/v1/app.apk")
        }.exceptionOrNull()
        assertTrue("Expected PolicyViolation for HTTP scheme, got $insecureErr", insecureErr is GitHubError.PolicyViolation)
    }

    @Test
    fun `19_multi_file_commit_timeout_recovery_retries_missing_and_skips_already_committed`() = runTest {
        connectAndSelectRepo()
        val twoFileChangeset = ProjectChangeset(
            id = "cs-multi",
            projectId = "octocat/demo",
            sessionId = "sess-multi",
            changes = listOf(
                FileChange(
                    relativePath = "src/A.kt",
                    originalContent = "a0",
                    newContent = "a1",
                    originalHash = sha256Hex("a0"),
                    rationale = "Update A",
                    selected = true,
                    rejected = false,
                ),
                FileChange(
                    relativePath = "src/B.kt",
                    originalContent = "b0",
                    newContent = "b1",
                    originalHash = sha256Hex("b0"),
                    rationale = "Update B",
                    selected = true,
                    rejected = false,
                ),
            ),
        )

        // Case A: branch creation times out BEFORE reaching GitHub -> recovery sees 404 -> retries branch creation
        val proposalA = repo.prepareCommitProposal(
            changeset = twoFileChangeset,
            workingBranch = "feat/multi-retry",
            commitMessage = "Multi retry",
        )
        server.enqueue(MockResponse().setBody("""{"object":{"sha":"base_sha_123"}}""")) // revalidate base
        server.enqueue(MockResponse().setBody("""{"sha":"base_sha_123","tree":{"sha":"base_tree_123"}}""")) // getCommitTreeSha
        server.enqueue(MockResponse().setBody("""{"sha":"tree_a"}""")) // createTree
        server.enqueue(MockResponse().setBody("""{"sha":"sha_file_2_retried"}""")) // createCommit
        server.enqueue(MockResponse().setSocketPolicy(okhttp3.mockwebserver.SocketPolicy.NO_RESPONSE)) // createBranch times out
        server.enqueue(MockResponse().setResponseCode(404)) // recovery check HEAD -> missing
        server.enqueue(MockResponse().setResponseCode(201).setBody("""{"ref":"refs/heads/feat/multi-retry","object":{"sha":"sha_file_2_retried"}}""")) // retry createBranch

        val resultA = repo.approveAndPublishProposal(proposalA.pushApprovalBindingHash)
        assertEquals("sha_file_2_retried", resultA.commitSha)

        // Case B: branch creation times out AFTER reaching GitHub -> recovery sees target SHA -> avoids duplicate creation
        val proposalB = repo.prepareCommitProposal(
            changeset = twoFileChangeset,
            workingBranch = "feat/multi-dedup",
            commitMessage = "Multi dedup",
        )
        server.enqueue(MockResponse().setBody("""{"object":{"sha":"base_sha_123"}}""")) // revalidate base
        server.enqueue(MockResponse().setBody("""{"sha":"base_sha_123","tree":{"sha":"base_tree_123"}}""")) // getCommitTreeSha
        server.enqueue(MockResponse().setBody("""{"sha":"tree_b"}""")) // createTree
        server.enqueue(MockResponse().setBody("""{"sha":"sha_file_2_already_landed"}""")) // createCommit
        server.enqueue(MockResponse().setSocketPolicy(okhttp3.mockwebserver.SocketPolicy.NO_RESPONSE)) // createBranch times out
        server.enqueue(MockResponse().setBody("""{"object":{"sha":"sha_file_2_already_landed"}}""")) // recovery check HEAD == target SHA

        val resultB = repo.approveAndPublishProposal(proposalB.pushApprovalBindingHash)
        assertEquals("sha_file_2_already_landed", resultB.commitSha)
    }

    @Test
    fun `20_disconnect_between_file_commits_aborts_remaining_writes_and_keeps_publish_result_null`() = runTest {
        connectAndSelectRepo()
        val twoFileChangeset = ProjectChangeset(
            id = "cs-disc",
            projectId = "octocat/demo",
            sessionId = "sess-disc",
            changes = listOf(
                FileChange("src/A.kt", "a0", "a1", sha256Hex("a0"), "A", selected = true, rejected = false),
                FileChange("src/B.kt", "b0", "b1", sha256Hex("b0"), "B", selected = true, rejected = false),
            ),
        )
        val proposal = repo.prepareCommitProposal(twoFileChangeset, "feat/mid-disconnect", "Mid disconnect")

        val branchRefWrites = AtomicInteger(0)
        server.dispatcher = object : Dispatcher() {
            override fun dispatch(request: RecordedRequest): MockResponse {
                val path = request.path.orEmpty()
                return when {
                    path.contains("/git/ref/heads/main") -> MockResponse().setBody("""{"object":{"sha":"base_sha_123"}}""")
                    path.contains("/git/commits/base_sha_123") && request.method == "GET" ->
                        MockResponse().setBody("""{"sha":"base_sha_123","tree":{"sha":"base_tree_123"}}""")
                    path.endsWith("/git/trees") && request.method == "POST" -> {
                        // Disconnect right after tree creation before commit/ref creation
                        repo.disconnect()
                        MockResponse().setBody("""{"sha":"tree_only"}""")
                    }
                    path.endsWith("/git/refs") && request.method == "POST" -> {
                        branchRefWrites.incrementAndGet()
                        MockResponse().setBody("""{"ref":"refs/heads/feat/mid-disconnect"}""")
                    }
                    else -> MockResponse().setResponseCode(404)
                }
            }
        }

        val err = runCatching {
            repo.approveAndPublishProposal(
                approvedPushHash = proposal.pushApprovalBindingHash,
                createPrTitle = "Should not open",
            )
        }.exceptionOrNull()

        assertTrue(
            "Expected AccessRevoked or CancellationException, got $err",
            err is GitHubError.AccessRevoked || err is kotlinx.coroutines.CancellationException,
        )
        assertEquals("Branch ref must never be written after disconnect", 0, branchRefWrites.get())
        assertNull("publishResult must remain null after disconnect", repo.workspace.value.publishResult)
    }

    @Test
    fun `21_cancelling_coroutine_immediately_cancels_blocked_okhttp_call_without_releasing_server_latch`() = runTest {
        val localServer = MockWebServer()
        val requestArrived = CountDownLatch(1)
        val neverReleased = CountDownLatch(1)
        localServer.dispatcher = object : Dispatcher() {
            override fun dispatch(request: RecordedRequest): MockResponse {
                requestArrived.countDown()
                neverReleased.await(10, TimeUnit.SECONDS)
                return MockResponse().setBody("""{"login":"octocat"}""")
            }
        }
        localServer.start()
        try {
            val slowClient = OkHttpClient.Builder()
                .readTimeout(10, TimeUnit.SECONDS)
                .connectTimeout(2, TimeUnit.SECONDS)
                .build()
            val baseUrl = localServer.url("/").toString().trimEnd('/')
            val slowApi = OkHttpGitHubApiClient(client = slowClient, apiBaseUrl = baseUrl, oauthBaseUrl = baseUrl)

            val job = launch(Dispatchers.Default) {
                slowApi.fetchUser("ghp_tok")
            }
            assertTrue("Server must receive request", requestArrived.await(2, TimeUnit.SECONDS))
            val startNanos = System.nanoTime()
            job.cancel()
            job.join()
            val elapsedMs = TimeUnit.NANOSECONDS.toMillis(System.nanoTime() - startNanos)
            assertTrue("Expected immediate OkHttp cancellation (<2000ms), took ${elapsedMs}ms", elapsedMs < 2_000)
        } finally {
            neverReleased.countDown()
            localServer.shutdown()
        }
    }

    @Test
    fun `22_cancelling_repository_operations_rethrows_cancellation_and_leaves_last_error_null`() = runTest {
        connectAndSelectRepo()
        val selectedRepo = accountStore.state.value.authorizedRepos.first()
        val requestArrived = CountDownLatch(1)
        val neverReleased = CountDownLatch(1)
        server.dispatcher = object : Dispatcher() {
            override fun dispatch(request: RecordedRequest): MockResponse {
                requestArrived.countDown()
                neverReleased.await(5, TimeUnit.SECONDS)
                return MockResponse().setBody("""[]""")
            }
        }
        try {
            var caught: Throwable? = null
            val job = launch(Dispatchers.Default) {
                try {
                    repo.selectRepository(selectedRepo)
                } catch (t: Throwable) {
                    caught = t
                    throw t
                }
            }
            assertTrue(requestArrived.await(2, TimeUnit.SECONDS))
            job.cancel()
            job.join()

            assertTrue(
                "Expected CancellationException, got $caught",
                caught is kotlinx.coroutines.CancellationException,
            )
            assertNull("Cancellation must not populate lastError", repo.workspace.value.lastError)
            assertFalse("isLoading must reset on cancellation", repo.workspace.value.isLoading)
        } finally {
            neverReleased.countDown()
        }
    }

    @Test
    fun `23_controller_cancels_stale_select_repository_and_guards_publish_as_single_flight`() = runTest {
        val localServer = MockWebServer()
        val repoAStarted = CountDownLatch(1)
        val releaseRepoA = CountDownLatch(1)
        val publishStarted = CountDownLatch(1)
        val releasePublish = CountDownLatch(1)
        val publishRefCount = AtomicInteger(0)

        localServer.dispatcher = object : Dispatcher() {
            override fun dispatch(request: RecordedRequest): MockResponse {
                val path = request.path.orEmpty()
                return when {
                    path == "/user" -> MockResponse().setBody("""{"login":"octocat"}""")
                    path.startsWith("/user/repos") -> MockResponse().setBody(
                        """[
                            {"id":1,"name":"repo-a","full_name":"octocat/repo-a","default_branch":"main","private":false,"owner":{"login":"octocat"}},
                            {"id":2,"name":"repo-b","full_name":"octocat/repo-b","default_branch":"main","private":false,"owner":{"login":"octocat"}}
                        ]""",
                    )
                    path.startsWith("/repos/octocat/repo-a/branches") -> {
                        repoAStarted.countDown()
                        releaseRepoA.await(2, TimeUnit.SECONDS)
                        MockResponse().setBody("""[{"name":"main","commit":{"sha":"sha_a"},"protected":false}]""")
                    }
                    path.startsWith("/repos/octocat/repo-a/git/trees/") ->
                        MockResponse().setBody("""{"tree":[{"path":"a.kt","type":"blob","sha":"1","size":5}]}""")
                    path.startsWith("/repos/octocat/repo-b/branches") ->
                        MockResponse().setBody("""[{"name":"main","commit":{"sha":"sha_b"},"protected":false}]""")
                    path.startsWith("/repos/octocat/repo-b/git/trees/") ->
                        MockResponse().setBody("""{"tree":[{"path":"b.kt","type":"blob","sha":"2","size":5}]}""")
                    path.contains("/git/ref/heads/main") -> {
                        publishStarted.countDown()
                        releasePublish.await(2, TimeUnit.SECONDS)
                        MockResponse().setBody("""{"object":{"sha":"sha_b"}}""")
                    }
                    path.contains("/git/commits/sha_b") && request.method == "GET" ->
                        MockResponse().setBody("""{"sha":"sha_b","tree":{"sha":"base_tree_b"}}""")
                    path.endsWith("/git/trees") && request.method == "POST" ->
                        MockResponse().setBody("""{"sha":"new_tree_b"}""")
                    path.endsWith("/git/commits") && request.method == "POST" ->
                        MockResponse().setBody("""{"sha":"commit_b"}""")
                    path.endsWith("/git/refs") && request.method == "POST" -> {
                        publishRefCount.incrementAndGet()
                        MockResponse().setBody("""{"ref":"refs/heads/feat/single-flight","object":{"sha":"commit_b"}}""")
                    }
                    else -> MockResponse().setResponseCode(404)
                }
            }
        }
        localServer.start()
        val controllerScope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        try {
            val localClient = OkHttpClient.Builder()
                .readTimeout(2, TimeUnit.SECONDS)
                .connectTimeout(2, TimeUnit.SECONDS)
                .build()
            val baseUrl = localServer.url("/").toString().trimEnd('/')
            val localApi = OkHttpGitHubApiClient(client = localClient, apiBaseUrl = baseUrl, oauthBaseUrl = baseUrl)
            val localStore = GitHubAccountStore(InMemoryGitHubTokenStorage())
            val localCache = GitHubProjectCache(tempFolder.newFolder("github_cache_ctrl"))
            val localRepo = GitHubRepository(localStore, localApi, localCache)
            val controller = GitHubController(localRepo, controllerScope)

            localRepo.connectWithPersonalToken("ghp_tok")
            val repoA = localStore.state.value.authorizedRepos[0]
            val repoB = localStore.state.value.authorizedRepos[1]

            // Rapidly switch repoA -> repoB; repoA must be cancelled and must not overwrite repoB
            controller.selectRepository(repoA)
            assertTrue(repoAStarted.await(2, TimeUnit.SECONDS))
            controller.selectRepository(repoB)
            releaseRepoA.countDown()

            val deadline = System.currentTimeMillis() + 3_000L
            while (
                (
                    controller.workspaceState.value.activeContext?.repo != "repo-b" ||
                        controller.workspaceState.value.isLoading
                    ) &&
                System.currentTimeMillis() < deadline
            ) {
                Thread.sleep(20)
            }
            assertEquals("repo-b", controller.workspaceState.value.selectedRepo?.name)
            assertEquals("repo-b", controller.workspaceState.value.activeContext?.repo)

            // Single-flight publish guard: duplicate taps while in flight only publish once
            val proposal = localRepo.prepareCommitProposal(sampleChangeset(), "feat/single-flight", "Single flight")
            controller.approveAndPublishProposal(proposal.pushApprovalBindingHash)
            assertTrue(publishStarted.await(2, TimeUnit.SECONDS))
            controller.approveAndPublishProposal(proposal.pushApprovalBindingHash)
            releasePublish.countDown()

            val pubDeadline = System.currentTimeMillis() + 3_000L
            while (controller.workspaceState.value.publishResult == null && System.currentTimeMillis() < pubDeadline) {
                Thread.sleep(20)
            }
            assertEquals("commit_b", controller.workspaceState.value.publishResult?.commitSha)
            assertEquals("Single-flight guard must prevent duplicate publish", 1, publishRefCount.get())
        } finally {
            releaseRepoA.countDown()
            releasePublish.countDown()
            controllerScope.cancel()
            localServer.shutdown()
        }
    }

    @Test
    fun `24_disconnect_cancels_fetch_selective_files_and_device_flow_cleans_up_pending_jobs`() = runTest {
        // Part A: device flow unregisters its tracked jobs on completion (zero leak)
        var fakeNow = 5_000_000L
        val deviceRepo = GitHubRepository(
            accountStore = accountStore,
            api = api,
            cache = cache,
            oauthClientId = "Iv1.testclientid",
            nowMillis = { fakeNow },
            delayMillis = { ms -> fakeNow += ms },
        )
        server.enqueue(
            MockResponse().setBody(
                """{"device_code":"dev_clean_1","user_code":"CLN1-1234","verification_uri":"https://github.com/login/device","expires_in":900,"interval":5}""",
            ),
        )
        server.enqueue(MockResponse().setBody("""{"access_token":"gho_clean_tok"}"""))
        server.enqueue(MockResponse().setBody("""{"login":"octocat"}"""))
        server.enqueue(MockResponse().setBody("""[]"""))
        deviceRepo.signInWithDeviceFlow()
        assertEquals("No pending jobs should remain after device flow completes", 0, accountStore.pendingJobCount())

        // Part B: disconnect() immediately cancels in-flight fetchSelectiveFiles
        val localServer = MockWebServer()
        val fetchStarted = CountDownLatch(1)
        val neverReleased = CountDownLatch(1)
        localServer.dispatcher = object : Dispatcher() {
            override fun dispatch(request: RecordedRequest): MockResponse {
                val path = request.path.orEmpty()
                return when {
                    path == "/user" -> MockResponse().setBody("""{"login":"octocat"}""")
                    path.startsWith("/user/repos") -> MockResponse().setBody(
                        """[{"id":1,"name":"demo","full_name":"octocat/demo","default_branch":"main","private":false,"owner":{"login":"octocat"}}]""",
                    )
                    path.startsWith("/repos/octocat/demo/branches") ->
                        MockResponse().setBody("""[{"name":"main","commit":{"sha":"base_sha"},"protected":false}]""")
                    path.startsWith("/repos/octocat/demo/git/trees/") ->
                        MockResponse().setBody("""{"tree":[{"path":"src/Slow.kt","type":"blob","sha":"1","size":10}]}""")
                    path.startsWith("/repos/octocat/demo/contents/") -> {
                        fetchStarted.countDown()
                        neverReleased.await(5, TimeUnit.SECONDS)
                        val encoded = Base64.getEncoder().encodeToString("slow".toByteArray())
                        MockResponse().setBody("""{"content":"$encoded"}""")
                    }
                    else -> MockResponse().setResponseCode(404)
                }
            }
        }
        localServer.start()
        try {
            val slowClient = OkHttpClient.Builder()
                .readTimeout(5, TimeUnit.SECONDS)
                .connectTimeout(2, TimeUnit.SECONDS)
                .build()
            val baseUrl = localServer.url("/").toString().trimEnd('/')
            val localApi = OkHttpGitHubApiClient(client = slowClient, apiBaseUrl = baseUrl, oauthBaseUrl = baseUrl)
            val localStore = GitHubAccountStore(InMemoryGitHubTokenStorage())
            val localCache = GitHubProjectCache(tempFolder.newFolder("github_cache_disc_fetch"))
            val localRepo = GitHubRepository(localStore, localApi, localCache)
            localRepo.connectWithPersonalToken("ghp_tok")
            localRepo.selectRepository(localStore.state.value.authorizedRepos.first())

            val job = launch(Dispatchers.Default) {
                localRepo.fetchSelectiveFiles(listOf("src/Slow.kt"))
            }
            assertTrue(fetchStarted.await(2, TimeUnit.SECONDS))
            val startNanos = System.nanoTime()
            localRepo.disconnect()
            job.join()
            val elapsedMs = TimeUnit.NANOSECONDS.toMillis(System.nanoTime() - startNanos)

            assertTrue("fetchSelectiveFiles must be cancelled by disconnect()", job.isCancelled)
            assertTrue("Expected immediate cancellation (<2000ms), took ${elapsedMs}ms", elapsedMs < 2_000L)
            assertEquals(0, localStore.pendingJobCount())
        } finally {
            neverReleased.countDown()
            localServer.shutdown()
        }
    }

    @Test
    fun `25_download_bytes_enforces_size_limit_on_content_length_and_streamed_body`() = runTest {
        val baseUrl = server.url("/").toString().trimEnd('/')
        val boundedApi = OkHttpGitHubApiClient(
            client = OkHttpClient.Builder().readTimeout(2, TimeUnit.SECONDS).build(),
            apiBaseUrl = baseUrl,
            oauthBaseUrl = baseUrl,
            maxDownloadBytes = 64L,
        )

        // 1. Within limit succeeds
        val okPayload = "a".repeat(64)
        server.enqueue(MockResponse().setBody(okPayload))
        val downloaded = boundedApi.downloadBytes("ghp_tok", "$baseUrl/artifact/ok.bin")
        assertEquals(64, downloaded.size)

        // 2. Content-Length exceeding limit throws PolicyViolation
        server.enqueue(MockResponse().setBody("b".repeat(128)))
        val contentLengthErr = runCatching {
            boundedApi.downloadBytes("ghp_tok", "$baseUrl/artifact/big.bin")
        }.exceptionOrNull()
        assertTrue(
            "Expected PolicyViolation for Content-Length > limit, got $contentLengthErr",
            contentLengthErr is GitHubError.PolicyViolation,
        )

        // 3. Chunked stream (unknown Content-Length) exceeding limit throws PolicyViolation
        server.enqueue(MockResponse().setChunkedBody("c".repeat(200), 32))
        val chunkedErr = runCatching {
            boundedApi.downloadBytes("ghp_tok", "$baseUrl/artifact/chunked.bin")
        }.exceptionOrNull()
        assertTrue(
            "Expected PolicyViolation for streamed overflow, got $chunkedErr",
            chunkedErr is GitHubError.PolicyViolation,
        )
    }

    @Test
    fun `26_atomic_multi_file_publish_uses_5_calls_zero_get_file_sha_preserves_mode_and_supports_blob_fallback`() = runTest {
        // Connect & select repo with an executable script (100755)
        server.enqueue(MockResponse().setBody("""{"login":"octocat"}"""))
        server.enqueue(MockResponse().setBody("""[{"id":1,"name":"demo","full_name":"octocat/demo","default_branch":"main","private":false,"owner":{"login":"octocat"}}]"""))
        repo.connectWithPersonalToken("ghp_tok")
        server.enqueue(MockResponse().setBody("""[{"name":"main","commit":{"sha":"base_sha_123"},"protected":true}]"""))
        server.enqueue(
            MockResponse().setBody(
                """{"tree":[
                    {"path":"scripts/run.sh","type":"blob","sha":"111","size":20,"mode":"100755"},
                    {"path":"src/A.kt","type":"blob","sha":"222","size":10,"mode":"100644"}
                ]}""",
            ),
        )
        repo.selectRepository(accountStore.state.value.authorizedRepos.first())

        val fiveFileChangeset = ProjectChangeset(
            id = "cs-5",
            projectId = "octocat/demo",
            sessionId = "sess-5",
            changes = listOf(
                FileChange("scripts/run.sh", "old", "#!/bin/sh\necho hi", sha256Hex("old"), "exec", true, false),
                FileChange("src/A.kt", "a0", "a1", sha256Hex("a0"), "A", true, false),
                FileChange("src/B.kt", "b0", "b1", sha256Hex("b0"), "B", true, false),
                FileChange("src/C.kt", "c0", "c1", sha256Hex("c0"), "C", true, false),
                FileChange("src/D.kt", "d0", "d1", sha256Hex("d0"), "D", true, false),
            ),
        )
        val proposal = repo.prepareCommitProposal(fiveFileChangeset, "feat/atomic-5", "Atomic 5-file commit")
        val requestsBefore = server.requestCount

        val recorded = Collections.synchronizedList(mutableListOf<Pair<String, String>>())
        var capturedTreeBody = ""
        server.dispatcher = object : Dispatcher() {
            override fun dispatch(request: RecordedRequest): MockResponse {
                val method = request.method.orEmpty()
                val path = request.path.orEmpty()
                recorded.add(method to path)
                return when {
                    method == "GET" && path.contains("/git/ref/heads/main") ->
                        MockResponse().setBody("""{"object":{"sha":"base_sha_123"}}""")
                    method == "GET" && path.contains("/git/commits/base_sha_123") ->
                        MockResponse().setBody("""{"sha":"base_sha_123","tree":{"sha":"base_tree_123"}}""")
                    method == "POST" && path.endsWith("/git/trees") -> {
                        capturedTreeBody = request.body.readUtf8()
                        MockResponse().setBody("""{"sha":"new_tree_atomic"}""")
                    }
                    method == "POST" && path.endsWith("/git/commits") ->
                        MockResponse().setBody("""{"sha":"new_commit_atomic"}""")
                    method == "POST" && path.endsWith("/git/refs") ->
                        MockResponse().setBody("""{"ref":"refs/heads/feat/atomic-5","object":{"sha":"new_commit_atomic"}}""")
                    else -> MockResponse().setResponseCode(404)
                }
            }
        }

        val result = repo.approveAndPublishProposal(proposal.pushApprovalBindingHash)
        assertEquals("new_commit_atomic", result.commitSha)
        assertEquals("5-file atomic publish must take exactly 5 API calls", 5, server.requestCount - requestsBefore)
        assertTrue("Zero /contents/ getFileSha calls expected", recorded.none { it.second.contains("/contents/") })
        assertTrue("Executable mode 100755 must be preserved", capturedTreeBody.contains("\"mode\":\"100755\""))

        // Verify large-payload fallback uses createBlob + sha references
        val blobService = GitHubPublishService(
            api = api,
            accountStore = accountStore,
            inlinePayloadLimitBytes = 10,
            maxConcurrentBlobUploads = 2,
        )
        val blobCalls = AtomicInteger(0)
        var blobTreeBody = ""
        server.dispatcher = object : Dispatcher() {
            override fun dispatch(request: RecordedRequest): MockResponse {
                val method = request.method.orEmpty()
                val path = request.path.orEmpty()
                return when {
                    method == "GET" && path.contains("/git/ref/heads/main") ->
                        MockResponse().setBody("""{"object":{"sha":"base_sha_123"}}""")
                    method == "GET" && path.contains("/git/commits/base_sha_123") ->
                        MockResponse().setBody("""{"sha":"base_sha_123","tree":{"sha":"base_tree_123"}}""")
                    method == "POST" && path.endsWith("/git/blobs") -> {
                        val n = blobCalls.incrementAndGet()
                        MockResponse().setBody("""{"sha":"blob_sha_$n"}""")
                    }
                    method == "POST" && path.endsWith("/git/trees") -> {
                        blobTreeBody = request.body.readUtf8()
                        MockResponse().setBody("""{"sha":"tree_via_blobs"}""")
                    }
                    method == "POST" && path.endsWith("/git/commits") ->
                        MockResponse().setBody("""{"sha":"commit_via_blobs"}""")
                    method == "POST" && path.endsWith("/git/refs") ->
                        MockResponse().setBody("""{"ref":"refs/heads/feat/atomic-5","object":{"sha":"commit_via_blobs"}}""")
                    else -> MockResponse().setResponseCode(404)
                }
            }
        }
        val blobResult = blobService.publishProposal(
            proposal = proposal,
            approvedPushHash = proposal.pushApprovalBindingHash,
            operationEpoch = accountStore.currentEpoch(),
        )
        assertEquals("commit_via_blobs", blobResult.commitSha)
        assertEquals("Expected 5 blob uploads for 5 files above inline limit", 5, blobCalls.get())
        assertTrue("Tree payload should reference blob SHAs", blobTreeBody.contains("blob_sha_"))
        assertFalse("Tree payload should not inline content when using blobs", blobTreeBody.contains("\"content\""))
    }

    @Test
    fun `27_controller_hydrates_authorized_repos_on_restored_session_startup`() = runTest {
        val sharedStorage = InMemoryGitHubTokenStorage()
        val firstStore = GitHubAccountStore(sharedStorage)
        val account = GitHubAccount(
            login = "octocat",
            name = "The Octocat",
            scopes = listOf("repo", "read:user"),
            authMethod = GitHubAuthMethod.PERSONAL_ACCESS_TOKEN,
        )
        firstStore.setConnected(account, "ghp_persisted_token")

        server.enqueue(
            MockResponse().setBody(
                """[{"id":42,"name":"restored-demo","full_name":"octocat/restored-demo","default_branch":"main","private":false,"owner":{"login":"octocat"}}]""",
            ),
        )

        val restoredStore = GitHubAccountStore(sharedStorage)
        assertTrue(restoredStore.state.value.isConnected)
        assertTrue(restoredStore.state.value.authorizedRepos.isEmpty())

        val restoredRepo = GitHubRepository(restoredStore, api, cache)
        val controllerScope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        try {
            val controller = GitHubController(restoredRepo, controllerScope)
            val hydratedState = withContext(Dispatchers.Default) {
                withTimeout(5_000) {
                    controller.accountState.first { it.authorizedRepos.isNotEmpty() && !it.isRefreshingRepos }
                }
            }
            assertEquals(listOf("octocat/restored-demo"), hydratedState.authorizedRepos.map { it.fullName })
            assertFalse(hydratedState.isRefreshingRepos)
            assertNull(hydratedState.lastError)
        } finally {
            controllerScope.cancel()
        }
    }

    @Test
    fun `28_disconnect_during_repo_refresh_cancels_request_and_discards_late_response`() = runTest {
        val sharedStorage = InMemoryGitHubTokenStorage()
        val firstStore = GitHubAccountStore(sharedStorage)
        firstStore.setConnected(
            GitHubAccount(login = "octocat", scopes = listOf("repo")),
            "ghp_refresh_cancel_token",
        )

        val fetchStarted = CountDownLatch(1)
        val releaseResponse = CountDownLatch(1)
        val localServer = MockWebServer()
        localServer.dispatcher = object : Dispatcher() {
            override fun dispatch(request: RecordedRequest): MockResponse {
                fetchStarted.countDown()
                releaseResponse.await(2, TimeUnit.SECONDS)
                return MockResponse().setBody(
                    """[{"id":7,"name":"late-repo","full_name":"octocat/late-repo","default_branch":"main","private":false,"owner":{"login":"octocat"}}]""",
                )
            }
        }
        localServer.start()
        val controllerScope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        try {
            val localClient = OkHttpClient.Builder()
                .readTimeout(2, TimeUnit.SECONDS)
                .connectTimeout(2, TimeUnit.SECONDS)
                .build()
            val baseUrl = localServer.url("/").toString().trimEnd('/')
            val localApi = OkHttpGitHubApiClient(client = localClient, apiBaseUrl = baseUrl, oauthBaseUrl = baseUrl)
            val restoredStore = GitHubAccountStore(sharedStorage)
            val localCache = GitHubProjectCache(tempFolder.newFolder("github_cache_refresh_cancel"))
            val restoredRepo = GitHubRepository(restoredStore, localApi, localCache)

            val controller = GitHubController(restoredRepo, controllerScope)
            assertTrue("Expected repository refresh request to start", fetchStarted.await(2, TimeUnit.SECONDS))

            controller.disconnect()
            releaseResponse.countDown()

            val finalState = restoredStore.state.value
            assertFalse("Account must remain disconnected", finalState.isConnected)
            assertTrue("Late response must not populate authorizedRepos", finalState.authorizedRepos.isEmpty())
            assertFalse("isRefreshingRepos must be false after disconnect", finalState.isRefreshingRepos)
            assertNull("Cancellation must not leave an error", finalState.lastError)
            assertNull("Token must be cleared on disconnect", restoredStore.currentToken())
        } finally {
            releaseResponse.countDown()
            controllerScope.cancel()
            localServer.shutdown()
        }
    }

    @Test
    fun `29_controller_deduplicates_concurrent_refresh_repositories_calls`() = runTest {
        val sharedStorage = InMemoryGitHubTokenStorage()
        val firstStore = GitHubAccountStore(sharedStorage)
        firstStore.setConnected(
            GitHubAccount(login = "octocat", scopes = listOf("repo")),
            "ghp_dedup_token",
        )

        val requestCount = AtomicInteger(0)
        val firstRequestStarted = CountDownLatch(1)
        val releaseFirstRequest = CountDownLatch(1)
        val localServer = MockWebServer()
        localServer.dispatcher = object : Dispatcher() {
            override fun dispatch(request: RecordedRequest): MockResponse {
                val count = requestCount.incrementAndGet()
                if (count == 1) {
                    firstRequestStarted.countDown()
                    releaseFirstRequest.await(2, TimeUnit.SECONDS)
                    return MockResponse().setBody(
                        """[{"id":1,"name":"first-load","full_name":"octocat/first-load","default_branch":"main","private":false,"owner":{"login":"octocat"}}]""",
                    )
                }
                return MockResponse().setBody(
                    """[{"id":2,"name":"second-load","full_name":"octocat/second-load","default_branch":"main","private":false,"owner":{"login":"octocat"}}]""",
                )
            }
        }
        localServer.start()
        val controllerScope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        try {
            val localClient = OkHttpClient.Builder()
                .readTimeout(2, TimeUnit.SECONDS)
                .connectTimeout(2, TimeUnit.SECONDS)
                .build()
            val baseUrl = localServer.url("/").toString().trimEnd('/')
            val localApi = OkHttpGitHubApiClient(client = localClient, apiBaseUrl = baseUrl, oauthBaseUrl = baseUrl)
            val restoredStore = GitHubAccountStore(sharedStorage)
            val localCache = GitHubProjectCache(tempFolder.newFolder("github_cache_refresh_dedup"))
            val restoredRepo = GitHubRepository(restoredStore, localApi, localCache)

            val controller = GitHubController(restoredRepo, controllerScope)
            assertTrue(firstRequestStarted.await(2, TimeUnit.SECONDS))

            // Concurrent manual refresh calls while initial hydration is in-flight must be deduplicated
            controller.refreshRepositories()
            controller.refreshRepositories()
            controller.refreshRepositories()
            releaseFirstRequest.countDown()

            val firstState = withContext(Dispatchers.Default) {
                withTimeout(5_000) {
                    controller.accountState.first { it.authorizedRepos.any { repo -> repo.name == "first-load" } && !it.isRefreshingRepos }
                }
            }
            assertEquals(1, requestCount.get())
            assertEquals(listOf("octocat/first-load"), firstState.authorizedRepos.map { it.fullName })

            // Allow the completed job's finally block to finish before issuing a fresh manual refresh
            withContext(Dispatchers.Default) { kotlinx.coroutines.delay(50) }

            // Subsequent manual refresh after completion must run a fresh request
            controller.refreshRepositories()
            val secondState = withContext(Dispatchers.Default) {
                withTimeout(5_000) {
                    controller.accountState.first { it.authorizedRepos.any { repo -> repo.name == "second-load" } && !it.isRefreshingRepos }
                }
            }
            assertEquals(2, requestCount.get())
            assertEquals(listOf("octocat/second-load"), secondState.authorizedRepos.map { it.fullName })
        } finally {
            releaseFirstRequest.countDown()
            controllerScope.cancel()
            localServer.shutdown()
        }
    }

    @Test
    fun `30_refresh_repositories_publishes_sanitized_error_without_leaking_token`() = runTest {
        val secretToken = "ghp_super_secret_refresh_token_123"
        val disconnectedErr = runCatching { repo.refreshRepositories() }.exceptionOrNull()
        assertTrue("Expected AccessRevoked when disconnected, got $disconnectedErr", disconnectedErr is GitHubError.AccessRevoked)

        accountStore.setConnected(
            GitHubAccount(login = "octocat", scopes = listOf("repo")),
            secretToken,
        )
        server.enqueue(
            MockResponse()
                .setResponseCode(500)
                .setBody("""{"message":"upstream failure for $secretToken"}"""),
        )

        val err = runCatching { repo.refreshRepositories() }.exceptionOrNull()
        assertNotNull("Expected refreshRepositories to throw on server error", err)
        val state = accountStore.state.value
        assertFalse("isRefreshingRepos must be cleared on failure", state.isRefreshingRepos)
        assertNotNull("Sanitized error must be published to accountState", state.lastError)
        assertFalse(
            "Error message must not leak the GitHub token",
            state.lastError!!.contains(secretToken),
        )
    }

    @Test
    fun `31_existing_working_branch_updates_with_fast_forward_patch_directly_and_on_already_exists`() = runTest {
        connectAndSelectRepo()
        val selectedRepo = accountStore.state.value.authorizedRepos.first()

        // Case A: workingBranch == baseBranch (non-default) -> directly calls PATCH updateBranchRef without POST createBranch
        server.enqueue(MockResponse().setBody("""{"tree":[{"path":"src/Main.kt","type":"blob","sha":"111","size":10}]}"""))
        repo.loadBranchTree(selectedRepo, GitHubBranch(name = "feat/existing", headSha = "feat_sha_123", isProtected = false))

        // Drain setup requests so we can assert exact publish request sequence
        repeat(server.requestCount) { server.takeRequest() }

        val directProposal = repo.prepareCommitProposal(
            changeset = sampleChangeset(),
            workingBranch = "feat/existing",
            commitMessage = "Update existing branch directly",
        )
        server.enqueue(MockResponse().setBody("""{"object":{"sha":"feat_sha_123"}}""")) // revalidate base
        server.enqueue(MockResponse().setBody("""{"sha":"feat_sha_123","tree":{"sha":"base_tree_123"}}""")) // getCommitTreeSha
        server.enqueue(MockResponse().setBody("""{"sha":"new_tree_direct"}""")) // createTree
        server.enqueue(MockResponse().setBody("""{"sha":"commit_sha_direct"}""")) // createCommit
        server.enqueue(MockResponse().setBody("""{"ref":"refs/heads/feat/existing","object":{"sha":"commit_sha_direct"}}""")) // PATCH updateBranchRef

        val directResult = repo.approveAndPublishProposal(directProposal.pushApprovalBindingHash)
        assertEquals("feat/existing", directResult.workingBranch)
        assertEquals("commit_sha_direct", directResult.commitSha)
        assertNull(repo.workspace.value.pendingProposal)

        val directRequests = List(5) { server.takeRequest() }
        assertTrue("Direct existing-branch update must not call POST /git/refs", directRequests.none { it.method == "POST" && it.path!!.endsWith("/git/refs") })
        val directPatch = directRequests.last()
        assertEquals("PATCH", directPatch.method)
        assertEquals("/repos/octocat/demo/git/refs/heads/feat%2Fexisting", directPatch.path)
        val directPatchBody = directPatch.body.readUtf8()
        assertTrue(directPatchBody.contains("\"sha\":\"commit_sha_direct\""))
        assertTrue(directPatchBody.contains("\"force\":false"))

        // Case B: workingBranch != baseBranch, but workingBranch already exists on GitHub -> 422 falls back to PATCH updateBranchRef
        server.enqueue(MockResponse().setBody("""{"tree":[{"path":"src/Main.kt","type":"blob","sha":"111","size":10}]}"""))
        repo.loadBranchTree(selectedRepo, GitHubBranch(name = "main", headSha = "base_sha_123", isProtected = true))
        server.takeRequest() // drain tree fetch

        val fallbackProposal = repo.prepareCommitProposal(
            changeset = sampleChangeset(),
            workingBranch = "feat/existing",
            commitMessage = "Update existing branch via fallback",
        )
        server.enqueue(MockResponse().setBody("""{"object":{"sha":"base_sha_123"}}""")) // revalidate base
        server.enqueue(MockResponse().setBody("""{"sha":"base_sha_123","tree":{"sha":"base_tree_123"}}""")) // getCommitTreeSha
        server.enqueue(MockResponse().setBody("""{"sha":"new_tree_fallback"}""")) // createTree
        server.enqueue(MockResponse().setBody("""{"sha":"commit_sha_fallback"}""")) // createCommit
        server.enqueue(MockResponse().setResponseCode(422).setBody("""{"message":"Reference already exists"}""")) // createBranch -> Divergence
        server.enqueue(MockResponse().setBody("""{"ref":"refs/heads/feat/existing","object":{"sha":"commit_sha_fallback"}}""")) // fallback PATCH updateBranchRef

        val fallbackResult = repo.approveAndPublishProposal(fallbackProposal.pushApprovalBindingHash)
        assertEquals("feat/existing", fallbackResult.workingBranch)
        assertEquals("commit_sha_fallback", fallbackResult.commitSha)
        assertNull(repo.workspace.value.pendingProposal)

        val fallbackRequests = List(6) { server.takeRequest() }
        assertEquals("POST", fallbackRequests[4].method)
        assertTrue(fallbackRequests[4].path!!.endsWith("/git/refs"))
        val fallbackPatch = fallbackRequests[5]
        assertEquals("PATCH", fallbackPatch.method)
        assertEquals("/repos/octocat/demo/git/refs/heads/feat%2Fexisting", fallbackPatch.path)
        val fallbackPatchBody = fallbackPatch.body.readUtf8()
        assertTrue(fallbackPatchBody.contains("\"sha\":\"commit_sha_fallback\""))
        assertTrue(fallbackPatchBody.contains("\"force\":false"))
    }

    @Test
    fun `32_update_branch_ref_timeout_recovery_avoids_duplicate_writes_and_retries_missing_update`() = runTest {
        connectAndSelectRepo()
        val selectedRepo = accountStore.state.value.authorizedRepos.first()
        server.enqueue(MockResponse().setBody("""{"tree":[{"path":"src/Main.kt","type":"blob","sha":"111","size":10}]}"""))
        repo.loadBranchTree(selectedRepo, GitHubBranch(name = "feat/existing", headSha = "feat_sha_123", isProtected = false))
        repeat(server.requestCount) { server.takeRequest() }

        // Case A: PATCH times out AFTER succeeding on GitHub -> recovery GET sees targetSha -> no duplicate PATCH
        val proposalLanded = repo.prepareCommitProposal(
            changeset = sampleChangeset(),
            workingBranch = "feat/existing",
            commitMessage = "Timeout after remote update",
        )
        server.enqueue(MockResponse().setBody("""{"object":{"sha":"feat_sha_123"}}""")) // revalidate base
        server.enqueue(MockResponse().setBody("""{"sha":"feat_sha_123","tree":{"sha":"base_tree_123"}}""")) // getCommitTreeSha
        server.enqueue(MockResponse().setBody("""{"sha":"tree_landed"}""")) // createTree
        server.enqueue(MockResponse().setBody("""{"sha":"commit_sha_landed"}""")) // createCommit
        server.enqueue(MockResponse().setSocketPolicy(SocketPolicy.NO_RESPONSE)) // PATCH times out
        server.enqueue(MockResponse().setBody("""{"object":{"sha":"commit_sha_landed"}}""")) // recovery GET == targetSha

        val requestCountBeforeLanded = server.requestCount
        val landedResult = repo.approveAndPublishProposal(proposalLanded.pushApprovalBindingHash)
        assertEquals("commit_sha_landed", landedResult.commitSha)
        val landedRequests = List(6) { server.takeRequest() }
        assertEquals("PATCH", landedRequests[4].method)
        assertEquals("GET", landedRequests[5].method)
        assertEquals("/repos/octocat/demo/git/ref/heads/feat%2Fexisting", landedRequests[5].path)
        assertEquals(requestCountBeforeLanded + 6, server.requestCount)

        // Case B: PATCH times out BEFORE reaching GitHub -> recovery GET sees old SHA -> retries PATCH with force=false
        val proposalRetry = repo.prepareCommitProposal(
            changeset = sampleChangeset(),
            workingBranch = "feat/existing",
            commitMessage = "Timeout before remote update",
        )
        server.enqueue(MockResponse().setBody("""{"object":{"sha":"feat_sha_123"}}""")) // revalidate base
        server.enqueue(MockResponse().setBody("""{"sha":"feat_sha_123","tree":{"sha":"base_tree_123"}}""")) // getCommitTreeSha
        server.enqueue(MockResponse().setBody("""{"sha":"tree_retry"}""")) // createTree
        server.enqueue(MockResponse().setBody("""{"sha":"commit_sha_retry"}""")) // createCommit
        server.enqueue(MockResponse().setSocketPolicy(SocketPolicy.NO_RESPONSE)) // PATCH times out
        server.enqueue(MockResponse().setBody("""{"object":{"sha":"feat_sha_123"}}""")) // recovery GET != targetSha
        server.enqueue(MockResponse().setBody("""{"ref":"refs/heads/feat/existing","object":{"sha":"commit_sha_retry"}}""")) // retry PATCH

        val retryResult = repo.approveAndPublishProposal(proposalRetry.pushApprovalBindingHash)
        assertEquals("commit_sha_retry", retryResult.commitSha)
        val retryRequests = List(7) { server.takeRequest() }
        assertEquals("PATCH", retryRequests[4].method)
        assertEquals("GET", retryRequests[5].method)
        assertEquals("PATCH", retryRequests[6].method)
        val retryPatchBody = retryRequests[6].body.readUtf8()
        assertTrue(retryPatchBody.contains("\"sha\":\"commit_sha_retry\""))
        assertTrue(retryPatchBody.contains("\"force\":false"))
    }

    @Test
    fun `33_non_fast_forward_branch_update_fails_with_divergence_and_preserves_proposal`() = runTest {
        connectAndSelectRepo()
        val selectedRepo = accountStore.state.value.authorizedRepos.first()

        // Case A: workingBranch != baseBranch, existing branch diverged -> POST 422 already exists -> PATCH 422 not a fast forward -> Divergence
        val fallbackProposal = repo.prepareCommitProposal(
            changeset = sampleChangeset(),
            workingBranch = "feat/diverged",
            commitMessage = "Diverged branch fallback",
        )
        server.enqueue(MockResponse().setBody("""{"object":{"sha":"base_sha_123"}}""")) // revalidate base
        server.enqueue(MockResponse().setBody("""{"sha":"base_sha_123","tree":{"sha":"base_tree_123"}}""")) // getCommitTreeSha
        server.enqueue(MockResponse().setBody("""{"sha":"tree_div"}""")) // createTree
        server.enqueue(MockResponse().setBody("""{"sha":"commit_div"}""")) // createCommit
        server.enqueue(MockResponse().setResponseCode(422).setBody("""{"message":"Reference already exists"}""")) // createBranch
        server.enqueue(MockResponse().setResponseCode(422).setBody("""{"message":"Update is not a fast forward"}""")) // updateBranchRef

        val fallbackErr = runCatching {
            repo.approveAndPublishProposal(fallbackProposal.pushApprovalBindingHash)
        }.exceptionOrNull()
        assertTrue("Expected GitHubError.Divergence, got $fallbackErr", fallbackErr is GitHubError.Divergence)
        assertNotNull("Proposal must be preserved on non-fast-forward divergence", repo.workspace.value.pendingProposal)

        // Case B: workingBranch == baseBranch, remote diverged between revalidate and PATCH -> PATCH 422 not a fast forward -> Divergence
        server.enqueue(MockResponse().setBody("""{"tree":[{"path":"src/Main.kt","type":"blob","sha":"111","size":10}]}"""))
        repo.loadBranchTree(selectedRepo, GitHubBranch(name = "feat/diverged", headSha = "feat_sha_123", isProtected = false))
        val directProposal = repo.prepareCommitProposal(
            changeset = sampleChangeset(),
            workingBranch = "feat/diverged",
            commitMessage = "Diverged branch direct",
        )
        server.enqueue(MockResponse().setBody("""{"object":{"sha":"feat_sha_123"}}""")) // revalidate base
        server.enqueue(MockResponse().setBody("""{"sha":"feat_sha_123","tree":{"sha":"base_tree_123"}}""")) // getCommitTreeSha
        server.enqueue(MockResponse().setBody("""{"sha":"tree_div_direct"}""")) // createTree
        server.enqueue(MockResponse().setBody("""{"sha":"commit_div_direct"}""")) // createCommit
        server.enqueue(MockResponse().setResponseCode(422).setBody("""{"message":"Update is not a fast forward"}""")) // updateBranchRef

        val directErr = runCatching {
            repo.approveAndPublishProposal(directProposal.pushApprovalBindingHash)
        }.exceptionOrNull()
        assertTrue("Expected GitHubError.Divergence, got $directErr", directErr is GitHubError.Divergence)
        assertNotNull("Proposal must be preserved on non-fast-forward divergence", repo.workspace.value.pendingProposal)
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
