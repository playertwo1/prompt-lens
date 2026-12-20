package io.github.playertwo1.promptlens.editor

import java.io.ByteArrayInputStream
import java.io.FileNotFoundException
import java.io.IOException
import java.io.InputStream
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class AttachmentReaderTest {

    private val ownUri = "content://io.github.playertwo1.promptlens.fileprovider/cache/x.txt"
    private val foreignUri = "content://com.android.providers.downloads.documents/document/42"

    /** Fonte de teste: entrega um fluxo fixo, ou lança a exceção configurada. */
    private class FakeSource(
        private val stream: () -> InputStream = { ByteArrayInputStream(ByteArray(0)) },
        private val name: String? = "notas.txt",
        private val openError: Throwable? = null,
    ) : AttachmentSource {
        override fun open(uri: String): InputStream {
            openError?.let { throw it }
            return stream()
        }

        override fun displayName(uri: String): String? = name
    }

    /** Fluxo que nunca termina: devolve bytes "a" indefinidamente e conta o que foi lido. */
    private class EndlessStream : InputStream() {
        var consumed = 0L
        override fun read(): Int {
            consumed++
            return 'a'.code
        }

        override fun read(b: ByteArray, off: Int, len: Int): Int {
            java.util.Arrays.fill(b, off, off + len, 'a'.code.toByte())
            consumed += len
            return len
        }
    }

    private fun reader(source: AttachmentSource, maxBytes: Int = MAX_ATTACHMENT_BYTES) =
        AttachmentReader(source = source, maxBytes = maxBytes)

    @Test
    fun readsPlainTextFromForeignContentUri() = runBlocking {
        val outcome = reader(FakeSource(stream = { ByteArrayInputStream("olá mundo".toByteArray()) }))
            .read(foreignUri)
        assertEquals(ReadOutcome.Ok(name = "notas.txt", text = "olá mundo"), outcome)
    }

    @Test
    fun infiniteStreamIsCutAtRealLimit() = runBlocking {
        val endless = EndlessStream()
        val outcome = reader(FakeSource(stream = { endless }), maxBytes = 64 * 1024).read(foreignUri)
        assertEquals(ReadOutcome.Rejected(RejectReason.TooLarge), outcome)
        // Lê no máximo o teto mais um bloco; nunca continua a ler o fluxo.
        assertTrue("leu ${endless.consumed} bytes", endless.consumed <= 64 * 1024 + 8 * 1024)
    }

    @Test
    fun declaredSmallSizeDoesNotBypassRealLimit() = runBlocking {
        // O tamanho declarado não existe na API: a contagem é sempre de bytes lidos.
        val big = ByteArray(MAX_ATTACHMENT_BYTES + 1) { 'x'.code.toByte() }
        val outcome = reader(FakeSource(stream = { ByteArrayInputStream(big) })).read(foreignUri)
        assertEquals(ReadOutcome.Rejected(RejectReason.TooLarge), outcome)
    }

    @Test
    fun exactlyAtLimitIsAccepted() = runBlocking {
        val exact = ByteArray(MAX_ATTACHMENT_BYTES) { 'x'.code.toByte() }
        val outcome = reader(FakeSource(stream = { ByteArrayInputStream(exact) })).read(foreignUri)
        assertTrue(outcome is ReadOutcome.Ok)
    }

    @Test
    fun nulByteMeansBinary() = runBlocking {
        val outcome = reader(FakeSource(stream = { ByteArrayInputStream(byteArrayOf(65, 0, 66)) })).read(foreignUri)
        assertEquals(ReadOutcome.Rejected(RejectReason.Binary), outcome)
    }

    @Test
    fun invalidUtf8MeansBinary() = runBlocking {
        val outcome = reader(FakeSource(stream = { ByteArrayInputStream(byteArrayOf(0xC3.toByte(), 0x28)) }))
            .read(foreignUri)
        assertEquals(ReadOutcome.Rejected(RejectReason.Binary), outcome)
    }

    @Test
    fun securityExceptionIsPermissionDenied() = runBlocking {
        val outcome = reader(FakeSource(openError = SecurityException("revogada"))).read(foreignUri)
        assertEquals(ReadOutcome.Rejected(RejectReason.PermissionDenied), outcome)
    }

    @Test
    fun fileNotFoundIsNotFound() = runBlocking {
        val outcome = reader(FakeSource(openError = FileNotFoundException("sumiu"))).read(foreignUri)
        assertEquals(ReadOutcome.Rejected(RejectReason.NotFound), outcome)
    }

    @Test
    fun ioErrorDuringReadIsReadFailed() = runBlocking {
        val broken = object : InputStream() {
            override fun read(): Int = throw IOException("quebrou")
            override fun read(b: ByteArray, off: Int, len: Int): Int = throw IOException("quebrou")
        }
        val outcome = reader(FakeSource(stream = { broken })).read(foreignUri)
        assertEquals(ReadOutcome.Rejected(RejectReason.ReadFailed), outcome)
    }

    @Test
    fun fileSchemeIsUnsupported() = runBlocking {
        val outcome = reader(FakeSource()).read("file:///sdcard/segredo.txt")
        assertEquals(ReadOutcome.Rejected(RejectReason.UnsupportedUri), outcome)
    }

    @Test
    fun httpSchemeIsUnsupported() = runBlocking {
        val outcome = reader(FakeSource()).read("https://exemplo.invalid/a.txt")
        assertEquals(ReadOutcome.Rejected(RejectReason.UnsupportedUri), outcome)
    }

    @Test
    fun malformedUriIsUnsupported() = runBlocking {
        val outcome = reader(FakeSource()).read("content://[não é uri")
        assertEquals(ReadOutcome.Rejected(RejectReason.UnsupportedUri), outcome)
    }

    @Test
    fun ownAppContentIsRefused() = runBlocking {
        val outcome = reader(FakeSource(stream = { ByteArrayInputStream("x".toByteArray()) })).read(ownUri)
        assertEquals(ReadOutcome.Rejected(RejectReason.OwnContent), outcome)
    }

    @Test
    fun readingIsCancellable() {
        val slow = object : InputStream() {
            override fun read(): Int = 0
            override fun read(b: ByteArray, off: Int, len: Int): Int {
                Thread.sleep(20)
                java.util.Arrays.fill(b, off, off + len, 'a'.code.toByte())
                return len
            }
        }
        var timedOut = false
        try {
            runBlocking {
                withTimeout(100) { reader(FakeSource(stream = { slow })).read(foreignUri) }
            }
        } catch (expected: kotlinx.coroutines.TimeoutCancellationException) {
            timedOut = true
        }
        assertTrue("leitura não cancelou", timedOut)
    }

    @Test
    fun sanitizeFileNameKeepsOnlyLastSegment() {
        assertEquals("nota.txt", sanitizeFileName("C:\\Users\\x\\nota.txt"))
        assertEquals("passwd", sanitizeFileName("../../etc/passwd"))
    }

    @Test
    fun sanitizeFileNameDropsControlAndBidiCharacters() {
        assertEquals("abc.txt", sanitizeFileName("a\u202Ebc.txt"))
        assertEquals("ab.txt", sanitizeFileName("a\nb.txt"))
    }

    @Test
    fun sanitizeFileNameFallsBackAndHidesDotFiles() {
        assertEquals(FALLBACK_FILE_NAME, sanitizeFileName("   "))
        assertEquals(FALLBACK_FILE_NAME, sanitizeFileName(null))
        assertEquals("oculto", sanitizeFileName(".oculto"))
    }

    @Test
    fun sanitizeFileNameLimitsLength() {
        val long = "n".repeat(300) + ".txt"
        assertEquals(80, sanitizeFileName(long).codePointCount(0, sanitizeFileName(long).length))
    }
}
