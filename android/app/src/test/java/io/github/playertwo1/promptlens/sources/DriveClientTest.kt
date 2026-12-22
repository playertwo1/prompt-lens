package io.github.playertwo1.promptlens.sources

import kotlinx.coroutines.runBlocking
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test

/** Testes do DriveClient sobre MockWebServer cobrindo exportação, limites, 401 único, 429, 403 e redirecionamento. */
class DriveClientTest {
    private lateinit var server: MockWebServer

    @Before
    fun setUp() {
        server = MockWebServer()
        server.start()
    }

    @After
    fun tearDown() {
        server.shutdown()
    }

    private fun baseUrl(): String = server.url("/drive/v3").toString().trimEnd('/')

    @Test
    fun metadataRequestsSupportsAllDrivesAndParsesFields() = runBlocking {
        server.enqueue(
            MockResponse().setBody(
                """
                {
                  "id": "file_123",
                  "name": "Plano.gdoc",
                  "mimeType": "application/vnd.google-apps.document",
                  "version": "12",
                  "headRevisionId": "rev-head-9",
                  "modifiedTime": "2026-04-19T12:00:00Z",
                  "md5Checksum": null,
                  "size": "4096",
                  "trashed": false,
                  "capabilities": { "canDownload": true }
                }
                """.trimIndent(),
            ),
        )

        val client = DriveClient(token = { "tok-1" }, baseUrl = baseUrl())
        val result = client.metadata("file_123") as RemoteResult.Ok

        val recorded = server.takeRequest()
        assertEquals("Bearer tok-1", recorded.getHeader("Authorization"))
        assertTrue(recorded.path!!.contains("supportsAllDrives=true"))
        assertTrue(recorded.path!!.contains("headRevisionId"))
        assertEquals("rev-head-9", result.value.effectiveRevision)
        assertEquals(4096L, result.value.size)
        assertTrue(result.value.canDownload)
        assertFalse(result.value.trashed)
    }

    @Test
    fun exportsDocsSheetsSlidesAndDownloadsPlainText() = runBlocking {
        server.enqueue(MockResponse().setBody("Conteúdo do Doc"))
        server.enqueue(MockResponse().setBody("col1,col2\n1,2"))
        server.enqueue(MockResponse().setBody("Slide 1"))
        server.enqueue(MockResponse().setBody("# README"))

        val client = DriveClient(token = { "tok-1" }, baseUrl = baseUrl())

        val doc = (client.readText("idDoc1", DriveClient.MIME_GOOGLE_DOC) as RemoteResult.Ok).value
        assertEquals("Conteúdo do Doc", doc.text)
        assertNull(doc.warning)
        assertTrue(server.takeRequest().path!!.contains("/files/idDoc1/export?mimeType=text%2Fplain&supportsAllDrives=true"))

        val sheet = (client.readText("idSheet1", DriveClient.MIME_GOOGLE_SHEET) as RemoteResult.Ok).value
        assertEquals("col1,col2\n1,2", sheet.text)
        assertNotNull(sheet.warning)
        assertTrue(server.takeRequest().path!!.contains("/files/idSheet1/export?mimeType=text%2Fcsv&supportsAllDrives=true"))

        val slides = (client.readText("idSlide1", DriveClient.MIME_GOOGLE_SLIDES) as RemoteResult.Ok).value
        assertEquals("Slide 1", slides.text)
        assertTrue(server.takeRequest().path!!.contains("/files/idSlide1/export?mimeType=text%2Fplain&supportsAllDrives=true"))

        val md = (client.readText("idMd1", "text/markdown") as RemoteResult.Ok).value
        assertEquals("# README", md.text)
        assertTrue(server.takeRequest().path!!.contains("/files/idMd1?alt=media&supportsAllDrives=true"))
    }

    @Test
    fun emptyFileReturnsOkNeverError() = runBlocking {
        server.enqueue(MockResponse().setResponseCode(200).setBody(""))
        val client = DriveClient(token = { "tok-1" }, baseUrl = baseUrl())
        val result = client.readText("empty_1", "text/plain") as RemoteResult.Ok
        assertEquals("", result.value.text)
        assertFalse(result.value.truncated)
    }

    @Test
    fun unsupportedMimeAndInvalidFileIdFailWithoutNetworkCall() = runBlocking {
        val client = DriveClient(token = { "tok-1" }, baseUrl = baseUrl())

        assertEquals(
            RemoteResult.Failure(SourceState.Unsupported),
            client.readText("valid_id", "application/pdf"),
        )
        assertTrue(client.metadata("../etc/passwd") is RemoteResult.Failure)
        assertTrue(client.readText("bad/id?x=1", "text/plain") is RemoteResult.Failure)
        assertEquals(0, server.requestCount)
    }

    @Test
    fun truncatesStreamAtUtf8AccentBoundaryWithoutCorruptChars() = runBlocking {
        // "olá mundo": 'o'(1) + 'l'(1) + 'á'(2 bytes C3 A1) -> limite 3 corta no meio do 'á'
        server.enqueue(MockResponse().setBody("olá mundo"))
        // "a€b": 'a'(1) + '€'(3 bytes E2 82 AC) -> limite 3 corta no meio do '€'
        server.enqueue(MockResponse().setBody("a€b"))

        val client = DriveClient(token = { "tok-1" }, baseUrl = baseUrl(), maxBytes = 3)

        val accented = (client.readText("acc1", "text/plain") as RemoteResult.Ok).value
        assertEquals("ol", accented.text)
        assertTrue(accented.truncated)
        assertFalse(accented.text.contains('\uFFFD'))
        assertFalse(accented.toString().contains("ol"))

        val euro = (client.readText("eur1", "text/plain") as RemoteResult.Ok).value
        assertEquals("a", euro.text)
        assertTrue(euro.truncated)
        assertFalse(euro.text.contains('\uFFFD'))
    }

    @Test
    fun unauthorizedRefreshesTokenExactlyOnceAndSucceeds() = runBlocking {
        server.enqueue(MockResponse().setResponseCode(401))
        server.enqueue(MockResponse().setResponseCode(200).setBody("ok"))

        val refreshCalls = mutableListOf<Boolean>()
        val client = DriveClient(
            token = { force ->
                refreshCalls.add(force)
                if (force) "tok-novo" else "tok-antigo"
            },
            baseUrl = baseUrl(),
        )

        val result = client.readText("file1", "text/plain") as RemoteResult.Ok
        assertEquals("ok", result.value.text)
        assertEquals(listOf(false, true), refreshCalls)
        assertEquals(2, server.requestCount)
        assertEquals("Bearer tok-antigo", server.takeRequest().getHeader("Authorization"))
        assertEquals("Bearer tok-novo", server.takeRequest().getHeader("Authorization"))
    }

    @Test
    fun secondUnauthorizedReturnsReauthRequiredWithoutLooping() = runBlocking {
        server.enqueue(MockResponse().setResponseCode(401))
        server.enqueue(MockResponse().setResponseCode(401))

        var refreshCount = 0
        val client = DriveClient(
            token = { force ->
                if (force) refreshCount++
                if (force) "tok-2" else "tok-1"
            },
            baseUrl = baseUrl(),
        )

        val result = client.readText("file1", "text/plain")
        assertEquals(RemoteResult.Failure(SourceState.ReauthRequired), result)
        assertEquals(1, refreshCount)
        assertEquals(2, server.requestCount)
    }

    @Test
    fun maps403RateLimitVsNoAccess404And429WithoutRetryLoop() = runBlocking {
        server.enqueue(
            MockResponse().setResponseCode(403).setBody(
                """{"error":{"code":403,"errors":[{"domain":"usageLimits","reason":"userRateLimitExceeded"}]}}""",
            ),
        )
        server.enqueue(
            MockResponse().setResponseCode(403).setBody(
                """{"error":{"code":403,"errors":[{"domain":"global","reason":"insufficientFilePermissions"}]}}""",
            ),
        )
        server.enqueue(
            MockResponse().setResponseCode(403).setBody(
                """{"error":{"code":403,"errors":[{"domain":"global","reason":"exportSizeLimitExceeded"}]}}""",
            ),
        )
        server.enqueue(MockResponse().setResponseCode(404))
        server.enqueue(MockResponse().setResponseCode(429).addHeader("Retry-After", "45"))

        val client = DriveClient(token = { "tok-1" }, baseUrl = baseUrl())

        assertEquals(
            RemoteResult.Failure(SourceState.RateLimited(null)),
            client.readText("f1", "text/plain"),
        )
        assertEquals(
            RemoteResult.Failure(SourceState.NoAccess),
            client.readText("f2", "text/plain"),
        )
        assertEquals(
            RemoteResult.Failure(SourceState.TooLarge),
            client.readText("f3", DriveClient.MIME_GOOGLE_DOC),
        )
        assertEquals(
            RemoteResult.Failure(SourceState.Removed),
            client.readText("f4", "text/plain"),
        )
        assertEquals(
            RemoteResult.Failure(SourceState.RateLimited(45L)),
            client.readText("f5", "text/plain"),
        )
        assertEquals(5, server.requestCount)
    }

    @Test
    fun blocksCrossHostRedirectSoAuthorizationNeverLeaks() = runBlocking {
        val otherServer = MockWebServer()
        otherServer.start()
        try {
            server.enqueue(
                MockResponse()
                    .setResponseCode(302)
                    .addHeader("Location", otherServer.url("/steal").toString()),
            )

            val client = DriveClient(token = { "tok-secreto" }, baseUrl = baseUrl())
            val result = client.readText("f1", "text/plain")

            assertTrue(result is RemoteResult.Failure)
            assertEquals(0, otherServer.requestCount)
        } finally {
            otherServer.shutdown()
        }
    }

    @Test
    fun networkFailureMapsToOffline() = runBlocking {
        val url = baseUrl()
        server.shutdown()
        val client = DriveClient(token = { "tok-1" }, baseUrl = url)
        assertEquals(
            RemoteResult.Failure(SourceState.Offline(copiaDe = null)),
            client.metadata("f1"),
        )
    }
}
