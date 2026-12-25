package io.github.playertwo1.promptlens.core

import java.io.File
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class AgentHintsTest {
    private val dateRegex = Regex("^\\d{4}-\\d{2}-\\d{2}$")

    private fun fixture(): File =
        listOf("../../docs/qa/refinamento", "../docs/qa/refinamento", "docs/qa/refinamento")
            .map { File(it, "dicas-destino.json") }
            .firstOrNull { it.isFile }
            ?: error("Fixture dicas-destino.json não encontrada a partir de ${File(".").absolutePath}")

    private fun JsonObject.nullableString(key: String): String? {
        val el = this[key] ?: return null
        return if (el is JsonNull) null else el.jsonPrimitive.content
    }

    @Test
    fun tableMetadataInvariants() {
        val table = agentHintTable()
        assertTrue(table.isNotEmpty())
        for (entry in table) {
            assertTrue("target vazio", entry.target.trim().isNotEmpty())
            assertTrue("pattern vazio", entry.pattern.trim().isNotEmpty())
            assertTrue("hint vazio", entry.hint.trim().isNotEmpty())
            assertTrue("source vazio", entry.source.trim().isNotEmpty())
            assertTrue(
                "verifiedAt inválido para ${entry.target}: ${entry.verifiedAt}",
                dateRegex.matches(entry.verifiedAt),
            )
            assertNull(
                "nenhuma dica por modelo sem medição R1: ${entry.target}",
                entry.modelPattern,
            )
        }
    }

    @Test
    fun matchesSharedFixture() {
        val cases = Json.parseToJsonElement(fixture().readText()).jsonArray.map { it.jsonObject }
        assertTrue(cases.isNotEmpty())
        for (case in cases) {
            val agent = case.getValue("agent").jsonPrimitive.content
            val model = case.nullableString("model")
            val entry = agentHintFor(agent, model)
            assertEquals("target para agent=$agent model=$model", case.nullableString("target"), entry?.target)
            assertEquals("hint para agent=$agent model=$model", case.nullableString("hint"), entry?.hint)
            assertEquals("source para agent=$agent model=$model", case.nullableString("source"), entry?.source)
            assertEquals("verifiedAt para agent=$agent model=$model", case.nullableString("verifiedAt"), entry?.verifiedAt)
            if (model == null) {
                assertEquals("agentHint($agent)", case.nullableString("hint"), agentHint(agent))
            }
        }
    }
}
