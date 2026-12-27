package io.github.playertwo1.promptlens.core

import java.io.File
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** Paridade byte a byte com Rust: mesmos casos de `docs/qa/refinamento/enxame-casos.json`. */
class SwarmContractFixtureTest {
    private fun fixture(): File =
        listOf("../../docs/qa/refinamento", "../docs/qa/refinamento", "docs/qa/refinamento")
            .map { File(it, "enxame-casos.json") }
            .firstOrNull { it.isFile }
            ?: error("Fixture enxame-casos.json não encontrada a partir de ${File(".").absolutePath}")

    private fun JsonObject.text(key: String): String = this[key]?.jsonPrimitive?.content.orEmpty()

    private fun JsonObject.list(key: String): List<JsonElement> = this[key]?.jsonArray.orEmpty()

    @Test
    fun matchesSharedFixtureByteForByte() {
        val cases = Json.parseToJsonElement(fixture().readText())
            .jsonObject.getValue("casos").jsonArray.map { it.jsonObject }
        assertTrue(cases.isNotEmpty())
        for (case in cases) {
            val targetWire = case.text("target").ifEmpty { "antigravity" }
            val subagentTarget = case.text("subagent_target").ifEmpty { "research" }
            val draft = SwarmPromptDraft(
                template = SwarmTemplateId.fromWireName(case.text("template"))!!,
                target = SwarmTarget.fromWireName(targetWire)!!,
                goal = case.text("goal"),
                slices = case.list("slices").map { it.jsonObject }.map {
                    WorkerSlice(
                        name = it.text("name"),
                        owns = it.text("owns"),
                        avoid = it.text("avoid"),
                        dependsOn = it.text("depends_on"),
                        doneWhen = it.text("done_when"),
                        returns = it.text("returns"),
                    )
                },
                constraints = case.list("constraints").map { it.jsonPrimitive.content },
                verification = case.text("verification"),
                verifierModel = case.text("verifier_model"),
                subagentTarget = subagentTarget,
                leanMode = case["leanMode"]?.jsonPrimitive?.booleanOrNull ?: false,
            )
            assertEquals("${case.text("nome")} (pt)", case.text("pt"), renderSwarmPrompt(draft, "pt-BR"))
            assertEquals("${case.text("nome")} (en)", case.text("en"), renderSwarmPrompt(draft, "en"))
        }
    }
}
