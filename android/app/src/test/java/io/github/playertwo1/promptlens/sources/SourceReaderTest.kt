package io.github.playertwo1.promptlens.sources

import io.github.playertwo1.promptlens.agent.AccountRef
import kotlinx.coroutines.runBlocking
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import java.io.File
import java.nio.file.Files
import java.util.concurrent.atomic.AtomicLong

/** Testes do SourceReader: revisão alterada, offline com allowStale, revogação com zero bytes e descarte por epoch. */
class SourceReaderTest {
    private lateinit var server: MockWebServer
    private lateinit var tempDir: File

    private val testCipher = object : SourceCipher {
        override fun seal(plain: ByteArray): ByteArray = ByteArray(plain.size) { i -> (plain[i].toInt() xor 0x33).toByte() }
        override fun open(sealed: ByteArray): ByteArray = ByteArray(sealed.size) { i -> (sealed[i].toInt() xor 0x33).toByte() }
    }

    @Before
    fun setUp() {
        server = MockWebServer()
        server.start()
        tempDir = Files.createTempDirectory("source-reader-test-").toFile()
    }

    @After
    fun tearDown() {
        server.shutdown()
        tempDir.deleteRecursively()
    }

    private fun baseUrl(): String = server.url("/drive/v3").toString().trimEnd('/')

    private fun driveSource(
        projectId: String = "proj-atlas",
        revision: String = "rev-1",
    ) = SourceRef(
        id = "f-doc-1",
        projectId = projectId,
        kind = SourceKind.Drive,
        account = AccountRef("google", "conta-a", null),
        itemId = "doc_atlas_1",
        name = "Especificação",
        path = null,
        revision = revision,
        mimeType = DriveClient.MIME_GOOGLE_DOC,
        linkedAt = 1000L,
        readAt = null,
    )

    private fun metadataJson(
        revision: String,
        trashed: Boolean = false,
        canDownload: Boolean = true,
    ): String = """
        {
          "id": "doc_atlas_1",
          "name": "Especificação",
          "mimeType": "application/vnd.google-apps.document",
          "headRevisionId": "$revision",
          "trashed": $trashed,
          "capabilities": { "canDownload": $canDownload }
        }
    """.trimIndent()

    @Test
    fun reusesCacheWhenRevisionMatchesAndRefetchesWhenRevisionChanges() = runBlocking {
        val store = SourceStore(File(tempDir, "sources.json"))
        val cache = SourceCache(File(tempDir, "cache"), testCipher)
        val clock = AtomicLong(10_000L)
        val source = driveSource(revision = "rev-1")
        store.link(source)

        val client = DriveClient(token = { "tok-1" }, baseUrl = baseUrl())
        val reader = SourceReader({ client }, cache, store, nowMs = { clock.get() })

        // 1ª leitura: baixa conteúdo e grava cache
        server.enqueue(MockResponse().setBody(metadataJson("rev-1")))
        server.enqueue(MockResponse().setBody("Versão 1"))
        val first = reader.read(source)
        assertEquals(SourceState.Ok, first.state)
        assertEquals("Versão 1", first.content)
        assertFalse(first.fromCache)
        assertEquals(2, server.requestCount)

        // 2ª leitura com mesma revisão: reutiliza cache sem baixar conteúdo novamente
        clock.set(20_000L)
        server.enqueue(MockResponse().setBody(metadataJson("rev-1")))
        val second = reader.read(first.source)
        assertEquals(SourceState.Ok, second.state)
        assertEquals("Versão 1", second.content)
        assertTrue(second.fromCache)
        assertFalse(second.revisionChanged)
        assertEquals(3, server.requestCount)

        // 3ª leitura com revisão alterada na origem: baixa nova versão e atualiza vínculo
        clock.set(30_000L)
        server.enqueue(MockResponse().setBody(metadataJson("rev-2")))
        server.enqueue(MockResponse().setBody("Versão 2 atualizada"))
        val third = reader.read(second.source)
        assertEquals(SourceState.Ok, third.state)
        assertEquals("Versão 2 atualizada", third.content)
        assertEquals("rev-2", third.source.revision)
        assertFalse(third.fromCache)
        assertTrue(third.revisionChanged)
        assertEquals("rev-2", store.listFor("proj-atlas").single().revision)
    }

    @Test
    fun offlineReportsCopyAgeAndRequiresExplicitAllowStale() = runBlocking {
        val cache = SourceCache(File(tempDir, "cache"), testCipher)
        val source = driveSource(revision = "rev-1")
        cache.put(source, CachedSourceEntry("rev-1", "Cópia local", cachedAt = 5_555L))

        val url = baseUrl()
        server.shutdown()
        val client = DriveClient(token = { "tok-1" }, baseUrl = url)
        val reader = SourceReader({ client }, cache)

        // Sem confirmação explícita: informa idade da cópia, mas não entrega conteúdo
        val withoutChoice = reader.read(source, allowStale = false)
        assertEquals(SourceState.Offline(copiaDe = 5_555L), withoutChoice.state)
        assertNull(withoutChoice.content)
        assertFalse(withoutChoice.stale)

        // Com escolha explícita: entrega cópia local marcada como stale
        val withChoice = reader.read(source, allowStale = true)
        assertEquals(SourceState.Offline(copiaDe = 5_555L), withChoice.state)
        assertEquals("Cópia local", withChoice.content)
        assertTrue(withChoice.stale)
        assertTrue(withChoice.fromCache)
    }

    @Test
    fun revokedSourceDeliversZeroBytesEvenWithAllowStale() = runBlocking {
        val cache = SourceCache(File(tempDir, "cache"), testCipher)
        val source = driveSource(revision = "rev-1")
        cache.put(source, CachedSourceEntry("rev-1", "MARCADOR-PRIVADO-7f3a", cachedAt = 4_000L))

        val client = DriveClient(token = { "tok-1" }, baseUrl = baseUrl())
        val reader = SourceReader({ client }, cache)

        reader.revoke(source)
        val result = reader.read(source, allowStale = true)
        assertEquals(SourceState.Revoked, result.state)
        assertNull(result.content)
        assertEquals(0, server.requestCount)
    }

    @Test
    fun responseFromPreviousAccountEpochIsDiscardedAndNotCached() = runBlocking {
        val cache = SourceCache(File(tempDir, "cache"), testCipher)
        val epoch = AtomicLong(1L)
        val source = driveSource(revision = "rev-1")

        server.enqueue(MockResponse().setBody(metadataJson("rev-1")))
        val client = DriveClient(
            token = {
                // Simula troca de conta enquanto a chamada está em andamento
                epoch.set(2L)
                "tok-conta-antiga"
            },
            baseUrl = baseUrl(),
        )
        val reader = SourceReader({ client }, cache, currentEpoch = { epoch.get() })

        val result = reader.read(source)
        assertTrue(result.discarded)
        assertNull(result.content)
        assertNull(cache.get(source))
    }

    @Test
    fun trashedAndNonDownloadableReturnRemovedAndNoAccess() = runBlocking {
        val cache = SourceCache(File(tempDir, "cache"), testCipher)
        val source = driveSource(revision = "rev-1")
        val client = DriveClient(token = { "tok-1" }, baseUrl = baseUrl())
        val reader = SourceReader({ client }, cache)

        server.enqueue(MockResponse().setBody(metadataJson("rev-1", trashed = true)))
        val removed = reader.read(source)
        assertEquals(SourceState.Removed, removed.state)
        assertNull(removed.content)

        server.enqueue(MockResponse().setBody(metadataJson("rev-1", canDownload = false)))
        val noAccess = reader.read(source)
        assertEquals(SourceState.NoAccess, noAccess.state)
        assertNull(noAccess.content)
    }

    @Test
    fun bodyCutHalfwayIsAFailureAndNeverFreesTheCopy() = runBlocking {
        val cache = SourceCache(File(tempDir, "cache"), testCipher)
        val reader = SourceReader({ DriveClient(token = { "tok" }, baseUrl = baseUrl()) }, cache)
        server.enqueue(MockResponse().setBody(metadataJson("rev-1")))
        server.enqueue(
            MockResponse().setBody("x".repeat(100_000)).setSocketPolicy(okhttp3.mockwebserver.SocketPolicy.DISCONNECT_DURING_RESPONSE_BODY),
        )
        assertTrue(reader.read(driveSource()).state == SourceState.Failed(reason = RemoteHttp.NETWORK))
    }

    @Test
    fun fullDiskDoesNotLoseASuccessfulRead() = runBlocking {
        val broken = object : SourceCipher {
            override fun seal(plain: ByteArray): ByteArray = throw java.io.IOException("cheio")
            override fun open(sealed: ByteArray): ByteArray = sealed
        }
        val reader = SourceReader({ DriveClient(token = { "tok" }, baseUrl = baseUrl()) }, SourceCache(File(tempDir, "cache"), broken))
        server.enqueue(MockResponse().setBody(metadataJson("rev-1")))
        server.enqueue(MockResponse().setBody("texto"))
        assertEquals("texto", reader.read(driveSource()).content)
    }

    @Test
    fun checkReadWithMetadataAndRemoteFailureDoNotRevokeOrPurgeAfterEpochAdvances() = runBlocking {
        val cache = SourceCache(File(tempDir, "cache"), testCipher)
        val source = driveSource(revision = "rev-1")
        cache.put(source, CachedSourceEntry("rev-1", "Cópia válida", cachedAt = 1_000L))
        val epoch = AtomicLong(1L)

        // 1. check() with stale 401 after epoch advances must not revoke or purge cache
        val staleCheckClient = DriveClient(
            token = { force ->
                if (force) {
                    null
                } else {
                    epoch.incrementAndGet()
                    "tok-old"
                }
            },
            baseUrl = baseUrl(),
        )
        val reader = SourceReader({ staleCheckClient }, cache, currentEpoch = { epoch.get() })
        server.enqueue(MockResponse().setResponseCode(401))
        assertEquals(SourceState.Failed(reason = SourceReader.EPOCH_CHANGED), reader.check(source))
        assertFalse(cache.isRevoked(source))
        assertEquals("Cópia válida", cache.get(source)?.content)

        // 2. readWithMetadata() seeing trashed=true after epoch advances during call must not purge cache
        val calls = AtomicLong(0L)
        val trashedReader = SourceReader(
            remote = { DriveClient(token = { "tok-1" }, baseUrl = baseUrl()) },
            cache = cache,
            currentEpoch = {
                // First call captures startEpoch=1; second call (after metadata) returns 1 so we enter readWithMetadata();
                // third call inside block() returns 2 to simulate concurrent epoch advance.
                if (calls.incrementAndGet() >= 3L) 2L else 1L
            },
        )
        server.enqueue(MockResponse().setBody(metadataJson("rev-1", trashed = true)))
        val trashedResult = trashedReader.read(source)
        assertEquals(SourceState.Removed, trashedResult.state)
        assertFalse(cache.isRevoked(source))
        assertEquals("Cópia válida", cache.get(source)?.content)

        // 3. handleRemoteFailure() seeing 401 after epoch advances right before block() must not markRevoked
        val failureCalls = AtomicLong(0L)
        val failureReader = SourceReader(
            remote = { DriveClient(token = { force -> if (force) null else "tok-1" }, baseUrl = baseUrl()) },
            cache = cache,
            currentEpoch = {
                // 1st: startEpoch=1; 2nd: post-item check=1 -> enters handleRemoteFailure(); 3rd: inside block() -> 2
                if (failureCalls.incrementAndGet() >= 3L) 2L else 1L
            },
        )
        server.enqueue(MockResponse().setResponseCode(401))
        val failedResult = failureReader.read(source)
        assertEquals(SourceState.ReauthRequired, failedResult.state)
        assertFalse(cache.isRevoked(source))
        assertEquals("Cópia válida", cache.get(source)?.content)
    }
}
