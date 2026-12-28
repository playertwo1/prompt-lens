package io.github.playertwo1.promptlens.core

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

class FidelityTest {
    // O Gradle roda os testes com o diretório do módulo (android/core) como diretório atual.
    private val cases: List<JsonObject> by lazy {
        val file = File("../../docs/qa/refinamento/fidelidade-casos.json")
        Json.parseToJsonElement(file.readText()).jsonArray.map { it.jsonObject }
    }

    private fun JsonObject.string(key: String) = getValue(key).jsonPrimitive.content

    private fun JsonObject.expected(key: String) = getValue(key).jsonArray
        .map { it.jsonObject.string("kind") to it.jsonObject.string("text") }

    private fun List<Finding>.pairs() = map { it.kind.wire to it.text }

    @Test
    fun casosCompartilhadosBatemComORust() {
        assertTrue("são pelo menos 24 casos", cases.size >= 24)
        val good = cases.count { it.expected("missing").isEmpty() && it.expected("added").isEmpty() }
        assertTrue("metade dos casos são reescritas boas", good * 2 >= cases.size)
        val failures = cases.mapNotNull { case ->
            val report = checkFidelity(case.string("original"), case.string("context"), case.string("improved"))
            val got = report.missing.pairs() to report.added.pairs()
            val want = case.expected("missing") to case.expected("added")
            if (got == want) null else "${case.string("id")}: obtido $got, esperado $want"
        }
        assertEquals(emptyList<String>(), failures)
    }

    @Test
    fun listasLimitadasAVinteESemDuplicatas() {
        val original = (0 until 50).joinToString("") { "dir$it/arq$it.rs\n" }
        val report = checkFidelity(original, "", "")
        assertEquals(20, report.missing.size)
        assertEquals("dir0/arq0.rs", report.missing[0].text)
        assertEquals(1, checkFidelity("", "", "src/main.rs ".repeat(10)).added.size)
    }

    @Test
    fun textoGrandeTerminaComOLimite() {
        val big = "Use `src/a.rs` e 10 arquivos, não mexa nos testes. ".repeat(4000)
        assertTrue(big.length >= 200_000)
        assertTrue(checkFidelity(big, "", "").missing.size <= 20)
        assertTrue(checkFidelity("", "", big).added.size <= 20)
    }
}
