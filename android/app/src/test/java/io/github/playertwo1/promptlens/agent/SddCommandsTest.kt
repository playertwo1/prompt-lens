package io.github.playertwo1.promptlens.agent

import io.github.playertwo1.promptlens.core.sddPhaseHint
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

class SddCommandsTest {
    private fun loadFixture(): JsonObject {
        val candidates = listOf(
            File("../docs/qa/spec-kit/fixtures/comandos.json"),
            File("docs/qa/spec-kit/fixtures/comandos.json"),
            File("../../docs/qa/spec-kit/fixtures/comandos.json"),
        )
        val file = candidates.firstOrNull { it.exists() }
            ?: error("Fixture comandos.json não encontrada a partir de ${File(".").absolutePath}")
        return Json.parseToJsonElement(file.readText(Charsets.UTF_8)).jsonObject
    }

    private fun parseIntent(name: String): SddIntent = when (name) {
        "specify" -> SddIntent.Specify
        "clarify" -> SddIntent.Clarify
        "plan" -> SddIntent.Plan
        "tasks" -> SddIntent.Tasks
        "implement" -> SddIntent.Implement
        "analyze" -> SddIntent.Analyze
        "checklist" -> SddIntent.Checklist
        "converge" -> SddIntent.Converge
        "openspec_proposal" -> SddIntent.OpenSpecProposal
        "openspec_apply" -> SddIntent.OpenSpecApply
        "constitution" -> SddIntent.Constitution
        else -> error("Intenção desconhecida: $name")
    }

    private fun parseCapability(name: String): SddCapability = when (name) {
        "read_only" -> SddCapability.ReadOnly
        "write" -> SddCapability.Write
        else -> error("Capacidade desconhecida: $name")
    }

    private fun parseArtifact(name: String): SddArtifact = when (name) {
        "spec" -> SddArtifact.Spec
        "plan" -> SddArtifact.Plan
        "tasks" -> SddArtifact.Tasks
        else -> error("Artefato desconhecido: $name")
    }

    @Test
    fun cps10FixtureAndInvariantsMatchRust() {
        val root = loadFixture()
        val hints = mutableSetOf<String>()

        for (item in root.getValue("cps10_comandos").jsonArray) {
            val obj = item.jsonObject
            val texto = obj.getValue("texto").jsonPrimitive.content
            val info = recognizeSddCommand(texto)
            assertNotNull("Comando CPS10 deve ser reconhecido: $texto", info)
            info!!
            assertEquals(obj.getValue("comando_literal").jsonPrimitive.content, info.literal)
            assertEquals(parseIntent(obj.getValue("intencao").jsonPrimitive.content), info.intent)
            assertEquals(parseCapability(obj.getValue("capacidade").jsonPrimitive.content), info.capability)
            assertEquals(obj.getValue("resto").jsonPrimitive.content, info.rest)

            val expectedMissing = obj.getValue("insumos_ausentes_vazio").jsonArray.map {
                parseArtifact(it.jsonPrimitive.content)
            }
            assertEquals(expectedMissing, sddMissingInputs(info.intent, emptyList(), null))

            val hint = sddPhaseHint(info.literal, null)!!
            assertTrue("Hint deve ser único para ${info.intent}", hints.add(hint))
        }
        assertEquals(6, hints.size)

        for (item in root.getValue("variantes").jsonArray) {
            val obj = item.jsonObject
            val texto = obj.getValue("texto").jsonPrimitive.content
            val info = recognizeSddCommand(texto)
            assertNotNull("Variante deve ser reconhecida: $texto", info)
            info!!
            assertEquals(obj.getValue("comando_literal").jsonPrimitive.content, info.literal)
            assertEquals(parseIntent(obj.getValue("intencao").jsonPrimitive.content), info.intent)
            assertEquals(parseCapability(obj.getValue("capacidade").jsonPrimitive.content), info.capability)
            assertEquals(obj.getValue("resto").jsonPrimitive.content, info.rest)
        }

        for (item in root.getValue("fluxo_comum").jsonArray) {
            val texto = item.jsonPrimitive.content
            assertNull("Fluxo comum não deve ser reconhecido: $texto", recognizeSddCommand(texto))
        }

        for (item in root.getValue("contextos_insumos").jsonArray) {
            val obj = item.jsonObject
            val intent = parseIntent(obj.getValue("intencao").jsonPrimitive.content)
            val labels = obj.getValue("contexto").jsonArray.map { it.jsonPrimitive.content }
            val expected = obj.getValue("ausentes").jsonArray.map { parseArtifact(it.jsonPrimitive.content) }
            assertEquals(expected, sddMissingInputs(intent, labels, null))
        }
    }
}
