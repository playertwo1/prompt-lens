package io.github.playertwo1.promptlens.core

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.boolean
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

class ClarifyTest {
    private val cases: List<JsonObject> by lazy {
        val file = File("../../docs/qa/refinamento/perguntas-casos.json")
        Json.parseToJsonElement(file.readText()).jsonArray.map { it.jsonObject }
    }

    private fun JsonObject.string(key: String) = getValue(key).jsonPrimitive.content

    private fun kindFromWire(wire: String): ClarifyKind = when (wire) {
        "target" -> ClarifyKind.Target
        "expected_or_done" -> ClarifyKind.ExpectedOrDone
        "scope_boundary" -> ClarifyKind.ScopeBoundary
        else -> error("kind desconhecido: $wire")
    }

    @Test
    fun casosCompartilhadosBatemComORust() {
        assertTrue("são pelo menos 10 casos", cases.size >= 10)
        val failures = cases.mapNotNull { case ->
            val id = case.string("id")
            val lang = case.string("lang")
            if (case["kind_test"]?.jsonPrimitive?.content == "apply") {
                val original = case.string("original")
                val answers = case.getValue("answers").jsonArray.map { raw ->
                    val obj = raw.jsonObject
                    ClarifyQuestion(
                        kind = kindFromWire(obj.string("kind")),
                        prompt = obj.string("prompt"),
                    ) to obj.string("answer")
                }
                val got = applyClarifyAnswers(original, answers, lang)
                val want = case.string("expected_applied")
                if (got == want) null else "$id: obtido '$got', esperado '$want'"
            } else {
                val prompt = case.string("prompt")
                val isContinuation = case.getValue("is_continuation").jsonPrimitive.boolean
                val got = clarifyQuestions(prompt, isContinuation, lang).map { it.kind.wire to it.prompt }
                val want = case.getValue("expected").jsonArray.map { raw ->
                    val obj = raw.jsonObject
                    obj.string("kind") to obj.string("prompt")
                }
                assertTrue("$id: excedeu limite de 3", got.size <= 3)
                if (got == want) null else "$id: obtido $got, esperado $want"
            }
        }
        assertEquals(emptyList<String>(), failures)
    }

    @Test
    fun pulaTodosOsPrefixosSddComArgumentosEMantemSlashComum() {
        val sddCommands = listOf(
            "/speckit.taskstoissues 42",
            "/speckit-custom add login screen",
            "/openspec.archive auth-migration",
            "/openspec:explore auth-migration",
            "/openspec-verify auth-migration",
            "/OpenSpec.Archive auth-migration",
        )
        for (command in sddCommands) {
            assertEquals(
                "esperava pular comando SDD: $command",
                emptyList<ClarifyQuestion>(),
                clarifyQuestions(command, isContinuation = false, lang = "en"),
            )
        }
        val nonSdd = clarifyQuestions("/custom add a button", isContinuation = false, lang = "en")
        assertTrue("comando slash não-SDD com argumentos ainda deve gerar perguntas", nonSdd.isNotEmpty())
    }
}
