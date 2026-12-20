package io.github.playertwo1.promptlens.codex

import org.junit.Test

class SseParserTest {
    private fun parseWhole(text: String): List<SseParser.Event> {
        val parser = SseParser()
        val bytes = text.toByteArray(Charsets.UTF_8)
        parser.feed(bytes, 0, bytes.size)
        return parser.drain()
    }

    private fun parseByteByByte(text: String): List<SseParser.Event> {
        val parser = SseParser()
        val out = mutableListOf<SseParser.Event>()
        for (b in text.toByteArray(Charsets.UTF_8)) {
            parser.feed(byteArrayOf(b), 0, 1)
            out += parser.drain()
        }
        return out
    }

    @Test
    fun multiLineDataIsJoinedAndCommentsIgnored() {
        val events = parseWhole(": comentario\ndata: primeira\ndata: segunda\n\n")
        assertEquals(listOf(SseParser.Event(null, "primeira\nsegunda")), events)
    }

    @Test
    fun crlfAndBareCrLineEndingsAreAccepted() {
        val events = parseWhole("event: texto\r\ndata: 1\r\n\r\ndata: 2\r\r")
        assertEquals(
            listOf(SseParser.Event("texto", "1"), SseParser.Event(null, "2")),
            events,
        )
    }

    @Test
    fun crLfSplitAcrossFeedsIsOneLineEnding() {
        val parser = SseParser()
        parser.feed("data: a\r".toByteArray(), 0, 8)
        parser.feed("\n\r\n".toByteArray(), 0, 3)
        assertEquals(listOf(SseParser.Event(null, "a")), parser.drain())
    }

    @Test
    fun utf8SplitAtEveryByteIsReassembled() {
        val text = "data: é😀 ção\n\ndata: ótimo\n\n"
        assertEquals(parseWhole(text), parseByteByByte(text))
        assertEquals(
            listOf(SseParser.Event(null, "é😀 ção"), SseParser.Event(null, "ótimo")),
            parseByteByByte(text),
        )
    }

    @Test
    fun eventWithoutDataIsNotDispatched() {
        assertTrue(parseWhole("event: ping\n\n").isEmpty())
    }

    @Test
    fun incompleteTrailingEventIsDiscarded() {
        assertTrue(parseWhole("data: parcial").isEmpty())
        assertTrue(parseWhole("data: sem linha vazia\n").isEmpty())
    }

    @Test
    fun lineAboveLimitIsProtocolError() {
        val parser = SseParser(maxLineBytes = 16)
        val bytes = "data: ".plus("x".repeat(64)).plus("\n\n").toByteArray()
        assertFailsWith<CodexException> { parser.feed(bytes, 0, bytes.size) }
    }

    @Test
    fun eventAboveLimitIsProtocolError() {
        val parser = SseParser(maxEventBytes = 32)
        val bytes = ("data: " + "x".repeat(40) + "\n\n").toByteArray()
        assertFailsWith<CodexException> { parser.feed(bytes, 0, bytes.size) }
    }
}
