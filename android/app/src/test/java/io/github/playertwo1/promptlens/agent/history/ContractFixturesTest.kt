package io.github.playertwo1.promptlens.agent.history

import io.github.playertwo1.promptlens.agent.AgentRole
import io.github.playertwo1.promptlens.agent.MessageState
import io.github.playertwo1.promptlens.skills.InterviewCodec
import java.io.File
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** Exemplos versionados divididos com o desktop. O mesmo arquivo é lido pelos testes em Rust. */
class ContractFixturesTest {
    private fun cases(contract: String): List<Triple<String, String, JsonObject>> =
        root().getValue("cases").jsonArray.map { it.jsonObject }
            .filter { it.str("contract") == contract }
            .map { Triple(it.str("name"), it.str("expect"), it.getValue("value").jsonObject) }

    private fun outcome(result: Decoded<*>): String = when (result) {
        is Decoded.Ok -> "ok"
        is Decoded.Future -> "future"
        Decoded.Invalid -> "invalid"
    }

    @Test
    fun sessionExamplesDecodeAsDeclared() {
        val all = cases("session")
        assertTrue(all.isNotEmpty())
        all.forEach { (name, expected, value) ->
            assertEquals(name, expected, outcome(SessionCodec.decodeFull(value)))
        }
    }

    @Test
    fun sessionExampleKeepsOrderAndMarksTheRunningTurnAsInterrupted() {
        val value = cases("session").first { it.first == "valido" }.third
        val session = (SessionCodec.decodeFull(value) as Decoded.Ok).value

        assertEquals("proj-atlas", session.projectId)
        assertEquals(listOf("m1", "m2", "m3", "m4"), session.messages.map { it.id })
        assertEquals(AgentRole.User, session.messages.first().role)
        assertEquals("Search.kt", session.messages.first().attachments.single().name)
        assertEquals(MessageState.Interrupted, session.messages.last().state)
        assertEquals("Trecho par", session.messages.last().text)
    }

    @Test
    fun metadataAndMessagesSurviveARoundTrip() {
        val value = cases("session").first { it.first == "valido" }.third
        val session = (SessionCodec.decodeFull(value) as Decoded.Ok).value

        val meta = (SessionCodec.decodeMeta(SessionCodec.encodeMeta(session)) as Decoded.Ok).value
        assertEquals(session.copy(messages = emptyList(), loaded = false), meta)
        assertEquals(session.messages, session.messages.map { SessionCodec.decodeMessage(SessionCodec.encodeMessage(it)) })
    }

    @Test
    fun interviewExamplesDecodeAsDeclaredAndSurviveARoundTrip() {
        val all = cases("interview")
        assertTrue(all.isNotEmpty())
        all.forEach { (name, expected, value) ->
            val decoded = InterviewCodec.decode(value)
            assertEquals(name, expected, outcome(decoded))
            if (decoded is Decoded.Ok) assertEquals(decoded, InterviewCodec.decode(InterviewCodec.encode(decoded.value)))
        }
    }

    companion object {
        fun root(): JsonObject {
            val file = generateSequence(File("").absoluteFile) { it.parentFile }
                .map { File(it, "docs/qa/evolucao-v1/fixtures/contratos.json") }
                .first(File::exists)
            return Json.parseToJsonElement(file.readText()).jsonObject
        }
    }
}
