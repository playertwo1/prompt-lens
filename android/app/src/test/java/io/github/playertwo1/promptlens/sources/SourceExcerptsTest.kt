package io.github.playertwo1.promptlens.sources

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SourceExcerptsTest {
    @Test
    fun splitsByParagraphAndMarksGaps() {
        val parts = excerptsOf("\uFEFFUm\r\n\r\nDois\nlinhas\n\n\n\nTrês\n")
        assertEquals(listOf("Um", "Dois\nlinhas", "Três"), parts)
        assertEquals("Um\n\n[…]\n\nTrês", joinExcerpts(parts, setOf(2, 0)))
        assertEquals("Um\n\nDois\nlinhas", joinExcerpts(parts, setOf(0, 1)))
        assertEquals("", joinExcerpts(parts, emptySet()))
    }

    @Test
    fun longParagraphKeepsEveryCharacterAndNeverSplitsAnEmoji() {
        val text = "a" + "😀".repeat(2_000)
        val parts = excerptsOf(text)
        assertTrue(parts.size > 1)
        assertTrue(parts.none { it.first().isLowSurrogate() || it.last().isHighSurrogate() })
        assertEquals(text, parts.joinToString(""))
    }

    @Test
    fun attachmentIdRoundTripsAndIgnoresCommonIds() {
        val id = SourceAttachmentId("f1", staleAccepted = true, nonce = "x")
        assertEquals(id, SourceAttachmentId.parse(id.encode()))
        assertTrue(SourceAttachmentId.isSourceAttachment(id.encode()))
        assertNull(SourceAttachmentId.parse("7f0c-uuid"))
        assertTrue(!SourceAttachmentId.isSourceAttachment("7f0c-uuid"))
        for (malformed in listOf("fonte:", "fonte:atual:f1", "fonte:outro:f1:x", "fonte:atual::x", "fonte:atual:f1:")) {
            assertTrue(SourceAttachmentId.isSourceAttachment(malformed))
            assertNull(SourceAttachmentId.parse(malformed))
        }
    }
}
