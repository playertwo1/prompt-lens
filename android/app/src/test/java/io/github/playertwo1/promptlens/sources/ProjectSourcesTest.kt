package io.github.playertwo1.promptlens.sources

import android.content.Intent
import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.VaultKeys
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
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
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import java.io.File
import java.io.IOException
import java.net.InetAddress
import java.nio.file.Files
import java.security.ProviderException
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey

/** Jornada das fontes do Drive contra um servidor HTTP local: a rede e o cliente são os de produção. */
class ProjectSourcesTest {
    private class Doc(var version: Int, var text: String, val mime: String = DriveClient.MIME_GOOGLE_DOC)

    /** Drive de mentira, com permissão por token. */
    private class FakeDrive : Dispatcher() {
        val docs = ConcurrentHashMap<String, Doc>()
        val valid = ConcurrentHashMap.newKeySet<String>()
        var user = "conta-1"
        var cut = false
        val downloads = CopyOnWriteArrayList<String>()

        @Volatile var onMetadata: (() -> Unit)? = null

        override fun dispatch(request: RecordedRequest): MockResponse {
            if (cut) return MockResponse().setSocketPolicy(SocketPolicy.DISCONNECT_AFTER_REQUEST)
            val token = request.getHeader("Authorization").orEmpty().removePrefix("Bearer ")
            val path = request.requestUrl!!.encodedPath
            if (path.contains("/files/") && !path.endsWith("/export")) {
                onMetadata?.invoke()
            }
            if (token !in valid) return MockResponse().setResponseCode(401)
            if (path.endsWith("/about")) {
                return MockResponse().setBody("""{"user":{"permissionId":"$user","displayName":"Trabalho","emailAddress":"teste@example.com"}}""")
            }
            val id = path.substringAfter("/files/").substringBefore('/')
            val doc = docs[id] ?: return MockResponse().setResponseCode(404)
            if (path.endsWith("/export")) {
                downloads += id
                return MockResponse().setBody(doc.text)
            }
            return MockResponse().setBody("""{"id":"$id","name":"Doc $id","mimeType":"${doc.mime}","version":"${doc.version}","capabilities":{"canDownload":true}}""")
        }
    }

    private inner class FakeAuthorizer : DriveAuthorizer {
        var onPick: DriveAuth = DriveAuth.NeedsUser(ConsentPrompt(null))
        var onFinish: DriveAuth = DriveAuth.Cancelled
        var onSilent: DriveAuth = DriveAuth.NeedsUser(ConsentPrompt(null))
        val picks = CopyOnWriteArrayList<Pair<String?, List<String>>>()
        val cleared = CopyOnWriteArrayList<String>()
        var revoked: String? = null

        override suspend fun pick(email: String?, fileIds: List<String>): DriveAuth = onPick.also { picks += email to fileIds }
        override fun finish(data: Intent?): DriveAuth = onFinish
        override suspend fun silent(email: String): DriveAuth = onSilent
        override suspend fun clear(token: String) {
            cleared += token
        }
        override suspend fun revoke(email: String): Boolean {
            revoked = email
            return true
        }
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
        dir = Files.createTempDirectory("project-sources-").toFile()
        server = MockWebServer().apply {
            dispatcher = drive
            start(InetAddress.getByName("127.0.0.1"), 0)
        }
        drive.valid += "t1"
        drive.docs["docA"] = Doc(12, "Primeiro parágrafo.\n\nSegundo parágrafo.")
        auth.onFinish = DriveAuth.Granted("t1", listOf("docA"))
    }

    @After
    fun tearDown() {
        scope.cancel()
        runCatching { server.shutdown() }
        dir.deleteRecursively()
    }

    /** Uma instância nova sobre os mesmos arquivos equivale a reabrir o aplicativo. */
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

    private suspend inline fun <reified T : DriveFlow> ProjectSources.await(): T = withTimeout(10_000) { flow.first { it is T } as T }

    private fun ProjectSources.ticket(): String? = (flow.value as? DriveFlow.Working)?.ticket

    private suspend fun ProjectSources.link(projectId: String): SourceRef {
        connect(projectId)
        withTimeout(10_000) { flow.first { it is DriveFlow.Working && it.prompt != null } }
        promptShown()
        finish(projectId, null, ticket())
        val choosing = await<DriveFlow.Choosing>()
        assertTrue(state.value.sources.none { it.projectId == projectId })
        assertTrue(choosing.choices.all { it.selected })
        linkChosen()
        await<DriveFlow.Idle>()
        return state.value.sources.single { it.projectId == projectId }
    }

    private fun attachment(source: SourceRef, stale: Boolean = false) = SourceAttachmentId(source.id, stale, "n").encode()

    @Test
    fun linkSurvivesRestartAndShowsNewRevisionAfterRemoteEdit() = runBlocking {
        val source = open().link("atlas")
        val reopened = open()
        val persisted = reopened.state.value.sources.single()
        assertEquals(source.id, persisted.id)
        auth.onSilent = DriveAuth.Granted("t1")

        val first = reopened.read(persisted)
        assertEquals("12", first.source.revision)
        assertFalse(first.revisionChanged)

        drive.docs["docA"] = Doc(13, "Texto editado na origem.")
        val second = reopened.read(reopened.state.value.sources.single())
        assertTrue(second.revisionChanged)
        assertEquals("Texto editado na origem.", second.content)
        assertEquals("13", reopened.state.value.sources.single().revision)
    }

    @Test
    fun otherProjectNeverSeesTheLink() = runBlocking {
        val sources = open()
        sources.link("atlas")
        assertTrue(sources.state.value.sources.none { it.projectId == "boreal" })
        val file = File(dir, "sources.json").readText()
        assertFalse(file.contains("t1") || file.contains("example.com"))
    }

    @Test
    fun remoteRevocationBlocksSendAndErasesTheCopyEvenOffline() = runBlocking {
        val sources = open()
        val source = sources.link("atlas")
        assertNotNull(sources.read(source).content)
        assertEquals(SourceCheck.Ok, sources.check(listOf(attachment(source))))

        // Revogado no site do Google: o token cai e a renovação silenciosa exige a pessoa.
        drive.valid.clear()
        assertEquals(SourceCheck.Blocked, sources.check(listOf(attachment(source), "anexo-comum")))
        assertEquals(listOf(source.id), blocked.distinct())
        assertEquals(listOf("t1"), auth.cleared.toList())

        server.shutdown()
        val offline = open().read(source, allowStale = true)
        assertNull(offline.content)
        assertTrue(File(dir, "cache").walkTopDown().none { it.isFile })
    }

    @Test
    fun offlineAsksBeforeUsingTheCopyAndNeverConfirmsFreshExcerpts() = runBlocking {
        val sources = open()
        val source = sources.link("atlas")
        sources.read(source)
        server.shutdown()

        val asked = sources.read(source)
        assertTrue((asked.state as SourceState.Offline).copiaDe != null)
        assertNull(asked.content)
        assertNotNull(sources.read(source, allowStale = true).content)
        assertEquals(SourceCheck.Unconfirmed, sources.check(listOf(attachment(source))))
        assertEquals(SourceCheck.Ok, sources.check(listOf(attachment(source, stale = true))))
        assertTrue(blocked.isEmpty())
    }

    @Test
    fun disconnectRevokesErasesAndReconnectKeepsTheLink() = runBlocking {
        val sources = open()
        val source = sources.link("atlas")
        sources.read(source)
        assertEquals(DriveDisconnect.Done, sources.disconnect(sources.driveAccounts.first { it.isNotEmpty() }.single()))
        assertEquals("teste@example.com", auth.revoked)
        assertTrue(accounts.all().isEmpty())
        assertEquals(SourceCheck.Blocked, sources.check(listOf(attachment(source))))

        sources.connect("atlas", source.account)
        withTimeout(10_000) { sources.flow.first { it is DriveFlow.Working && it.prompt != null } }
        assertEquals(listOf("docA"), auth.picks.last().second)
        auth.onFinish = DriveAuth.Granted("t1")
        sources.finish("atlas", null, sources.ticket())
        sources.await<DriveFlow.Idle>()
        assertEquals("Primeiro parágrafo.\n\nSegundo parágrafo.", sources.read(source).content)
    }

    @Test
    fun lostAccessBlocksTheSameDocumentInEveryProject() = runBlocking {
        val sources = open()
        val atlas = sources.link("atlas")
        val boreal = sources.link("boreal")
        sources.read(atlas)
        sources.read(boreal)
        drive.docs.clear()
        assertEquals(SourceState.Removed, sources.read(atlas).state)
        assertEquals(setOf(atlas.id, boreal.id), blocked.toSet())
        assertTrue(File(dir, "cache").walkTopDown().none { it.isFile })
    }

    @Test
    fun onlyMissingNetworkAllowsAnAcceptedCopy() = runBlocking {
        val sources = open()
        val source = sources.link("atlas")
        sources.read(source)
        // A origem recusou o token e o Play Services falhou: a rede existe, então a cópia não serve.
        drive.valid.clear()
        auth.onSilent = DriveAuth.Unavailable
        assertEquals(SourceCheck.Unconfirmed, sources.check(listOf(attachment(source, stale = true))))
    }

    @Test
    fun timeoutAndTlsDoNotFreeAnAcceptedCopy() = runBlocking {
        val sources = open()
        val source = sources.link("atlas")
        sources.read(source)
        drive.cut = true
        assertEquals(SourceCheck.Unconfirmed, sources.check(listOf(attachment(source, stale = true))))
    }

    @Test
    fun answerToACancelledConsentIsIgnoredAndTheExpectedAccountSurvivesRestart() = runBlocking {
        val sources = open()
        val source = sources.link("atlas")
        sources.disconnect(sources.driveAccounts.first { it.isNotEmpty() }.single())
        sources.connect("atlas", source.account)
        withTimeout(10_000) { sources.flow.first { it is DriveFlow.Working && it.prompt != null } }
        val ticket = sources.ticket()
        sources.cancelFlow()
        sources.finish("atlas", null, ticket)
        assertEquals(DriveFlow.Idle, sources.flow.value)
        assertTrue(accounts.all().isEmpty())

        drive.user = "conta-2"
        val reopened = open()
        reopened.finish("atlas", null, ticket)
        assertEquals(DriveFailure.WrongAccount, reopened.await<DriveFlow.Failed>().reason)
        assertTrue(accounts.all().isEmpty())
    }

    @Test
    fun reconnectWithAnotherAccountIsRefused() = runBlocking {
        val sources = open()
        val source = sources.link("atlas")
        drive.user = "conta-2"
        sources.connect("atlas", source.account)
        withTimeout(10_000) { sources.flow.first { it is DriveFlow.Working && it.prompt != null } }
        sources.finish("atlas", null, sources.ticket())
        assertEquals(DriveFailure.WrongAccount, sources.await<DriveFlow.Failed>().reason)
        assertEquals(1, accounts.all().size)
    }

    @Test
    fun unlinkDropsDraftsAndBlocksLaterSend() = runBlocking {
        val sources = open()
        val source = sources.link("atlas")
        sources.read(source)
        assertTrue(sources.unlink(source))
        assertEquals(listOf(source.id), blocked.toList())
        assertEquals(SourceCheck.Blocked, sources.check(listOf(attachment(source))))
        assertTrue(drive.docs.containsKey("docA"))
    }

    @Test
    fun unreadableTypesAreShownButCannotBeLinked() = runBlocking {
        drive.docs["foto"] = Doc(1, "", "image/png")
        auth.onFinish = DriveAuth.Granted("t1", listOf("foto", "sumiu"))
        val sources = open()
        sources.connect("atlas")
        withTimeout(10_000) { sources.flow.first { it is DriveFlow.Working && it.prompt != null } }
        sources.finish("atlas", null, sources.ticket())
        val choosing = sources.await<DriveFlow.Choosing>()
        assertEquals(listOf(SourceState.Unsupported, SourceState.Removed), choosing.choices.map { it.state })
        sources.toggle("foto")
        assertTrue((sources.flow.value as DriveFlow.Choosing).choices.none { it.selected })
    }

    @Test
    fun missingRegistrationAndCancelAreTyped() = runBlocking {
        val sources = open()
        auth.onPick = DriveAuth.NotConfigured
        sources.connect("atlas")
        assertEquals(DriveFailure.NotConfigured, sources.await<DriveFlow.Failed>().reason)
        auth.onPick = DriveAuth.Cancelled
        sources.connect("atlas")
        sources.await<DriveFlow.Idle>()
        assertTrue(sources.state.value.sources.isEmpty())
    }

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

    @Test
    fun keystoreDriveAccountsCachesReadsUpdatesImmediatelyAndRetriesAfterIoError() = runBlocking {
        val vaultDir = File(dir, "drive-vault").apply { mkdirs() }
        val keys = CountingKeys()
        val first = DriveAccount("conta-1", "Trabalho", "um@example.com")
        val second = DriveAccount("conta-2", "Pessoal", "dois@example.com")
        val third = DriveAccount("conta-3", "Falhou", "tres@example.com")

        KeystoreDriveAccounts(vaultDir, keys).save(first)
        val reopened = KeystoreDriveAccounts(vaultDir, keys)
        keys.resetCounts()

        assertEquals(listOf(first), reopened.all())
        assertEquals(listOf(first), reopened.all())
        assertEquals(listOf(first), reopened.all())
        assertEquals(1, keys.findCalls)

        reopened.save(second)
        assertEquals(listOf(first, second), reopened.all())
        assertEquals(1, keys.findCalls)

        keys.failCreate = ProviderException("keystore indisponível")
        var writeFailed = false
        try {
            reopened.save(third)
        } catch (_: IOException) {
            writeFailed = true
        }
        assertTrue(writeFailed)
        keys.failCreate = null
        assertEquals(listOf(first, second), reopened.all())

        reopened.remove(first.id)
        assertEquals(listOf(second), reopened.all())
        assertEquals(1, keys.findCalls)

        val retryStore = KeystoreDriveAccounts(vaultDir, keys)
        keys.failFind = ProviderException("keystore fora")
        var readFailed = false
        try {
            retryStore.all()
        } catch (_: IOException) {
            readFailed = true
        }
        assertTrue(readFailed)

        keys.failFind = null
        keys.resetCounts()
        assertEquals(listOf(second), retryStore.all())
        assertEquals(listOf(second), retryStore.all())
        assertEquals(1, keys.findCalls)
    }

    @Test
    fun sharedOkHttpClientReusesConnectionsAcrossDriveClients() = runBlocking {
        val localServer = MockWebServer().apply { start() }
        val sharedClient = OkHttpClient()
        try {
            val metaJson = """{"id":"docA","name":"Doc A","mimeType":"${DriveClient.MIME_GOOGLE_DOC}","version":"1","capabilities":{"canDownload":true}}"""
            localServer.enqueue(MockResponse().setBody(metaJson))
            localServer.enqueue(MockResponse().setBody(metaJson))
            val base = localServer.url("/drive/v3").toString()

            val firstClient = DriveClient({ "t1" }, client = sharedClient, baseUrl = base)
            val secondClient = DriveClient({ "t1" }, client = sharedClient, baseUrl = base)

            assertTrue(firstClient.metadata("docA") is RemoteResult.Ok)
            assertTrue(secondClient.metadata("docA") is RemoteResult.Ok)

            val firstReq = localServer.takeRequest(5, TimeUnit.SECONDS)!!
            val secondReq = localServer.takeRequest(5, TimeUnit.SECONDS)!!
            assertEquals(0, firstReq.sequenceNumber)
            assertTrue("expected pooled connection reuse", secondReq.sequenceNumber > 0)
        } finally {
            sharedClient.dispatcher.executorService.shutdown()
            sharedClient.connectionPool.evictAll()
            localServer.shutdown()
        }
    }

    private class CountingKeys : VaultKeys {
        private var key: SecretKey? = null
        private val findCount = AtomicInteger(0)
        var failFind: Throwable? = null
        var failCreate: Throwable? = null

        val findCalls: Int get() = findCount.get()

        fun resetCounts() {
            findCount.set(0)
        }

        override fun find(): SecretKey? {
            failFind?.let { throw it }
            findCount.incrementAndGet()
            return key
        }

        override fun findOrCreate(): SecretKey {
            failCreate?.let { throw it }
            return key ?: KeyGenerator.getInstance("AES").apply { init(256) }.generateKey().also { key = it }
        }
    }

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
