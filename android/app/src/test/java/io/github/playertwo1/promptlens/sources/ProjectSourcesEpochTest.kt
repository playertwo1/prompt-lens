package io.github.playertwo1.promptlens.sources

import android.content.Intent
import io.github.playertwo1.promptlens.agent.AccountRef
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import okhttp3.mockwebserver.Dispatcher
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import okhttp3.mockwebserver.RecordedRequest
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import java.io.File
import java.net.InetAddress
import java.nio.file.Files
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

class ProjectSourcesEpochTest {
    private class FakeDrive : Dispatcher() {
        val docs = ConcurrentHashMap<String, String>()
        val valid = ConcurrentHashMap.newKeySet<String>()

        @Volatile var onMetadata: (() -> Unit)? = null

        override fun dispatch(request: RecordedRequest): MockResponse {
            val token = request.getHeader("Authorization").orEmpty().removePrefix("Bearer ")
            val path = request.requestUrl!!.encodedPath
            if (path.contains("/files/") && !path.endsWith("/export")) {
                onMetadata?.invoke()
            }
            val id = path.substringAfter("/files/").substringBefore('/')
            val text = docs[id]
            return when {
                token !in valid -> MockResponse().setResponseCode(401)
                path.endsWith("/about") -> MockResponse().setBody("""{"user":{"permissionId":"conta-1","displayName":"Trabalho","emailAddress":"teste@example.com"}}""")
                text == null -> MockResponse().setResponseCode(404)
                path.endsWith("/export") -> MockResponse().setBody(text)
                else -> MockResponse().setBody("""{"id":"$id","name":"Doc $id","mimeType":"${DriveClient.MIME_GOOGLE_DOC}","version":"12","capabilities":{"canDownload":true}}""")
            }
        }
    }

    private class FakeAuthorizer : DriveAuthorizer {
        var onFinish: DriveAuth = DriveAuth.Cancelled
        var onSilent: DriveAuth = DriveAuth.NeedsUser(ConsentPrompt(null))

        override suspend fun pick(email: String?, fileIds: List<String>): DriveAuth = DriveAuth.NeedsUser(ConsentPrompt(null))
        override fun finish(data: Intent?): DriveAuth = onFinish
        override suspend fun silent(email: String): DriveAuth = onSilent
        override suspend fun clear(token: String) = Unit
        override suspend fun revoke(email: String): Boolean = true
    }

    private class MemoryAccounts : DriveAccounts {
        private val list = CopyOnWriteArrayList<DriveAccount>()
        override suspend fun all(): List<DriveAccount> = list.toList()
        override suspend fun save(account: DriveAccount) {
            list.removeAll { it.id == account.id }
            list += account
        }
        override suspend fun remove(id: String) {
            list.removeAll { it.id == id }
        }
    }

    private val cipher = object : SourceCipher {
        override fun seal(plain: ByteArray) = plain.map { (it.toInt() xor 0x5A).toByte() }.toByteArray()
        override fun open(sealed: ByteArray) = seal(sealed)
    }

    private lateinit var server: MockWebServer
    private lateinit var dir: File
    private val drive = FakeDrive()
    private val auth = FakeAuthorizer()
    private val accounts = MemoryAccounts()
    private val blocked = CopyOnWriteArrayList<String>()
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)

    @Before
    fun setUp() {
        dir = Files.createTempDirectory("project-sources-epoch-").toFile()
        server = MockWebServer().apply {
            dispatcher = drive
            start(InetAddress.getByName("127.0.0.1"), 0)
        }
        drive.valid += "t1"
        drive.docs["docA"] = "Primeiro parágrafo.\n\nSegundo parágrafo."
        auth.onFinish = DriveAuth.Granted("t1", listOf("docA"))
    }

    @After
    fun tearDown() {
        scope.cancel()
        runCatching { server.shutdown() }
        dir.deleteRecursively()
    }

    private fun open(github: GitHubAccess? = null): ProjectSources {
        val base = "http://127.0.0.1:${server.port}/drive/v3"
        return ProjectSources(
            scope = scope,
            store = SourceStore(File(dir, "sources.json")),
            cache = SourceCache(File(dir, "cache"), cipher),
            accounts = accounts,
            authorizer = auth,
            driveClient = { token -> DriveClient(token, baseUrl = base) },
            github = github,
            onBlocked = { blocked += it },
        )
    }

    private suspend fun ProjectSources.link(projectId: String): SourceRef {
        connect(projectId)
        withTimeout(10_000) { flow.first { it is DriveFlow.Working && it.prompt != null } }
        promptShown()
        finish(projectId, null, (flow.value as? DriveFlow.Working)?.ticket)
        withTimeout(10_000) { flow.first { it is DriveFlow.Choosing } }
        linkChosen()
        withTimeout(10_000) { flow.first { it is DriveFlow.Idle } }
        return state.value.sources.single { it.projectId == projectId }
    }

    private fun attachment(source: SourceRef, stale: Boolean = false) = SourceAttachmentId(source.id, stale, "n").encode()

    @Test
    fun staleReadAndCheckFailuresAfterAccountRestoredDoNotRevokeOrCorruptHealth() = runBlocking {
        val sources = open()
        val source = sources.link("atlas")
        assertNotNull(sources.read(source).content)

        // 1. Stale ReauthRequired during read() after accountRestored()
        drive.valid.clear()
        val readReached = CountDownLatch(1)
        val releaseRead = CountDownLatch(1)
        drive.onMetadata = {
            readReached.countDown()
            releaseRead.await(5, TimeUnit.SECONDS)
        }
        val staleRead = async(Dispatchers.IO) { sources.read(source) }
        assertTrue(readReached.await(5, TimeUnit.SECONDS))
        sources.accountRestored(source.account)
        releaseRead.countDown()
        val readResult = withTimeout(10_000) { staleRead.await() }
        assertTrue(readResult.discarded)
        assertTrue(blocked.isEmpty())
        assertNull(sources.health.value[source.id])
        assertTrue(File(dir, "cache").walkTopDown().any { it.isFile })

        // 2. Stale Removed during check() after accountRestored()
        drive.valid += "t1"
        auth.onSilent = DriveAuth.Granted("t1")
        drive.docs.clear()
        val checkReached = CountDownLatch(1)
        val releaseCheck = CountDownLatch(1)
        drive.onMetadata = {
            checkReached.countDown()
            releaseCheck.await(5, TimeUnit.SECONDS)
        }
        val staleCheck = async(Dispatchers.IO) { sources.check(listOf(attachment(source))) }
        assertTrue(checkReached.await(5, TimeUnit.SECONDS))
        sources.accountRestored(source.account)
        releaseCheck.countDown()
        assertEquals(SourceCheck.Unconfirmed, withTimeout(10_000) { staleCheck.await() })
        assertTrue(blocked.isEmpty())
        assertNull(sources.health.value[source.id])
        assertTrue(File(dir, "cache").walkTopDown().any { it.isFile })
    }

    @Test
    fun staleFindUpdateFailureAfterAccountRestoredDoesNotRevokeRestoredAccount() = runBlocking {
        val ghServer = MockWebServer()
        val reached = CountDownLatch(1)
        val release = CountDownLatch(1)
        ghServer.dispatcher = object : Dispatcher() {
            override fun dispatch(request: RecordedRequest): MockResponse {
                reached.countDown()
                release.await(5, TimeUnit.SECONDS)
                return MockResponse().setResponseCode(401)
            }
        }
        ghServer.start(InetAddress.getByName("127.0.0.1"), 0)
        try {
            val ghBase = ghServer.url("/").toString().trimEnd('/')
            val ghAccess = GitHubAccess(
                github = { error("unused") },
                accounts = object : GitHubSourceAccounts {
                    override suspend fun all() = emptyList<GitHubSourceAccount>()
                    override suspend fun save(account: GitHubSourceAccount) = Unit
                    override suspend fun remove(id: String) = Unit
                },
                clientFor = { GitHubSourceClient({ "t-gh" }, baseUrl = ghBase) },
            )
            val sources = open(github = ghAccess)
            val source = SourceRef(
                id = "gh-1",
                projectId = "atlas",
                kind = SourceKind.GitHub,
                account = AccountRef(GitHubSourceAccount.PROVIDER_ID, "7"),
                itemId = "42",
                name = "README.md",
                path = "README.md",
                revision = "a".repeat(40),
                mimeType = "text/plain",
                linkedAt = 1000L,
                readAt = null,
                branch = "main",
            )
            assertTrue(sources.link(listOf(source)))
            SourceCache(File(dir, "cache"), cipher).put(source, CachedSourceEntry(source.revision, "ok", 1000L))

            val update = async(Dispatchers.IO) { sources.findUpdate(source) }
            assertTrue(reached.await(5, TimeUnit.SECONDS))
            sources.accountRestored(source.account)
            release.countDown()

            assertEquals(SourceUpdate.Failed(SourceState.ReauthRequired), withTimeout(10_000) { update.await() })
            assertTrue(blocked.isEmpty())
            assertNull(sources.health.value[source.id])
            assertTrue(File(dir, "cache").walkTopDown().any { it.isFile })
        } finally {
            ghServer.shutdown()
        }
    }

    @Test
    fun findUpdateSettlesHeadAndFileFailuresWithoutRevokingOnFileNoAccess() = runBlocking {
        val c1 = "c1".repeat(20)
        val c2 = "c2".repeat(20)
        var headResponse: MockResponse = MockResponse().setBody("""{"object":{"sha":"$c2"}}""")
        var fileResponse: MockResponse = MockResponse().setResponseCode(403).setBody("""{"message":"SAML"}""")
        val ghServer = MockWebServer()
        ghServer.dispatcher = object : Dispatcher() {
            override fun dispatch(request: RecordedRequest): MockResponse {
                val path = request.requestUrl!!.encodedPath
                return when {
                    path == "/repositories/42" -> MockResponse().setBody(
                        """{"id":42,"full_name":"atlas/app","name":"app","owner":{"login":"atlas"},"default_branch":"main","private":true,"permissions":{"pull":true}}""",
                    )
                    path == "/repositories/42/git/ref/heads/main" -> headResponse
                    path.startsWith("/repositories/42/git/trees/") -> fileResponse
                    else -> MockResponse().setResponseCode(404)
                }
            }
        }
        ghServer.start(InetAddress.getByName("127.0.0.1"), 0)
        try {
            val ghBase = ghServer.url("/").toString().trimEnd('/')
            val ghAccess = GitHubAccess(
                github = { error("unused") },
                accounts = object : GitHubSourceAccounts {
                    override suspend fun all() = emptyList<GitHubSourceAccount>()
                    override suspend fun save(account: GitHubSourceAccount) = Unit
                    override suspend fun remove(id: String) = Unit
                },
                clientFor = { GitHubSourceClient({ "t-gh" }, baseUrl = ghBase) },
            )
            val sources = open(github = ghAccess)
            val source = SourceRef(
                id = "gh-1",
                projectId = "atlas",
                kind = SourceKind.GitHub,
                account = AccountRef(GitHubSourceAccount.PROVIDER_ID, "7"),
                itemId = "42",
                name = "README.md",
                path = "README.md",
                revision = c1,
                mimeType = "text/plain",
                linkedAt = 1000L,
                readAt = null,
                branch = "main",
            )
            assertTrue(sources.link(listOf(source)))
            SourceCache(File(dir, "cache"), cipher).put(source, CachedSourceEntry(c1, "ok", 1000L))

            // file() NoAccess does not revoke the linked revision
            assertEquals(SourceUpdate.Failed(SourceState.NoAccess), sources.findUpdate(source))
            assertTrue(blocked.isEmpty())
            assertTrue(File(dir, "cache").walkTopDown().any { it.isFile })

            // head() RateLimited settles into _health
            headResponse = MockResponse().setResponseCode(429).addHeader("Retry-After", "15")
            assertEquals(SourceUpdate.Failed(SourceState.RateLimited(15)), sources.findUpdate(source))
            assertEquals(SourceState.RateLimited(15), sources.health.value[source.id])
            assertTrue(blocked.isEmpty())

            // head() ReauthRequired settles and ends the account
            headResponse = MockResponse().setResponseCode(401)
            assertEquals(SourceUpdate.Failed(SourceState.ReauthRequired), sources.findUpdate(source))
            assertEquals(SourceState.ReauthRequired, sources.health.value[source.id])
            assertEquals(listOf(source.id), blocked.toList())
            assertTrue(File(dir, "cache").walkTopDown().none { it.isFile })

            // Restore and verify file() ReauthRequired also settles
            blocked.clear()
            sources.accountRestored(source.account)
            SourceCache(File(dir, "cache"), cipher).put(source, CachedSourceEntry(c1, "ok", 1000L))
            headResponse = MockResponse().setBody("""{"object":{"sha":"$c2"}}""")
            fileResponse = MockResponse().setResponseCode(401)
            assertEquals(SourceUpdate.Failed(SourceState.ReauthRequired), sources.findUpdate(source))
            assertEquals(SourceState.ReauthRequired, sources.health.value[source.id])
            assertEquals(listOf(source.id), blocked.toList())
        } finally {
            ghServer.shutdown()
        }
    }

    @Test
    fun malformedSourceAttachmentIdsAreBlocked() = runBlocking {
        val sources = open()
        val malformed = listOf(
            "fonte:",
            "fonte:atual:only-two",
            "fonte:desconhecido:f1:n",
            "fonte:atual::n",
            "fonte:atual:f1:",
            "fonte:copia:f1:n:extra",
        )
        for (id in malformed) {
            assertEquals("expected Blocked for $id", SourceCheck.Blocked, sources.check(listOf("anexo-comum", id)))
        }
    }

    @Test
    fun offlineStaleAcceptedRequiresCachedCopy() = runBlocking {
        val sources = open()
        val source = sources.link("atlas")
        // Never read/cached before going offline
        server.shutdown()
        assertEquals(SourceCheck.Unconfirmed, sources.check(listOf(attachment(source, stale = true))))
        assertTrue(blocked.isEmpty())
    }
}
