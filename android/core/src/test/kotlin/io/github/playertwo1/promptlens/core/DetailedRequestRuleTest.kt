package io.github.playertwo1.promptlens.core

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

class DetailedRequestRuleTest {
    private fun longRequest(): String {
        val file = listOf("../../docs/qa/refinamento", "../docs/qa/refinamento", "docs/qa/refinamento")
            .map { File(it, "casos-melhorar.json") }
            .firstOrNull { it.isFile }
            ?: error("casos-melhorar.json não encontrado a partir de ${File(".").absolutePath}")
        return Json.parseToJsonElement(file.readText()).jsonObject.getValue("cases").jsonArray
            .map { it.jsonObject }
            .first { it.getValue("id").jsonPrimitive.content == "pedido-longo-detalhado" }
            .getValue("request").jsonPrimitive.content
    }

    @Test
    fun longDetailedRequestIsEditedNotRewrittenAndSentWhole() {
        val request = longRequest()
        assertTrue(request.length > 7_000)
        val input = buildEnhanceInput(EnhanceParams(prompt = request))
        assertTrue(input.system.contains("A request that is already detailed"))
        assertTrue(input.system.contains("Say each thing once"))
        assertTrue(input.user.contains("<request>\n$request\n</request>"))
    }
}
