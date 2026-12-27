package io.github.playertwo1.promptlens.core

import java.io.File
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.int
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class SwarmAdvisorTest {
    private val fixture: JsonObject = run {
        val file = listOf(
            "../../docs/qa/refinamento/modo-casos.json",
            "../docs/qa/refinamento/modo-casos.json",
            "docs/qa/refinamento/modo-casos.json",
        ).map(::File).firstOrNull { it.exists() }
            ?: error("modo-casos.json não encontrado a partir de ${File(".").absolutePath}")
        Json.parseToJsonElement(file.readText(Charsets.UTF_8)).jsonObject
    }

    private fun JsonObject.text(key: String) = getValue(key).jsonPrimitive.content
    private fun JsonObject.number(key: String) = getValue(key).jsonPrimitive.int
    private fun JsonObject.objects(key: String) = getValue(key).jsonArray.map { it.jsonObject }
    private fun JsonObject.strings(key: String) =
        getValue(key).jsonArray.map { it.jsonPrimitive.content }

    private fun answers(case: JsonObject) = ModeAnswers(
        split = ModeSplit.entries.single { it.wireName == case.text("split") },
        nature = ModeNature.entries.single { it.wireName == case.text("nature") },
        horizon = ModeHorizon.entries.single { it.wireName == case.text("horizon") },
        goalKind = ModeGoal.entries.single { it.wireName == case.text("goal_kind") },
    )

    private fun assertCase(case: JsonObject) {
        val advice = recommendMode(answers(case))
        assertEquals(case.toString(), case.text("mode"), advice.mode.wireName)
        assertEquals(case.toString(), case.text("reason"), advice.reason.wireName)
        assertEquals(case.toString(), case.strings("warnings"), advice.warnings.map { it.wireName })
    }

    @Test
    fun cobreAs81Combinacoes() {
        val cases = fixture.objects("combinacoes")
        assertEquals(81, cases.size)
        assertEquals(81, cases.map(::answers).toSet().size)
        cases.forEach(::assertCase)
    }

    @Test
    fun sobreposicoesDeRegras() {
        fixture.objects("sobreposicoes").forEach(::assertCase)
    }

    @Test
    fun correcaoCurtaNuncaRecomendaEnxame() {
        for (split in ModeSplit.entries) {
            for (goal in ModeGoal.entries) {
                val advice = recommendMode(
                    ModeAnswers(split, ModeNature.Routine, ModeHorizon.Minutes, goal),
                )
                val expected =
                    if (split == ModeSplit.SideTask) WorkMode.Subagent else WorkMode.SingleAgent
                assertEquals(expected, advice.mode)
                assertTrue(advice.warnings.isEmpty())
            }
        }
    }

    @Test
    fun avisosDeFatias() {
        for (case in fixture.objects("fatias")) {
            val expected = case.objects("avisos").map { w ->
                when (val kind = w.text("tipo")) {
                    "same_path" -> SliceWarning.SamePath(w.number("a"), w.number("b"))
                    "nested" -> SliceWarning.Nested(w.number("externo"), w.number("interno"))
                    "too_many" -> SliceWarning.TooMany(w.number("quantidade"))
                    else -> error("aviso desconhecido: $kind")
                }
            }
            assertEquals(case.toString(), expected, sliceWarnings(case.strings("donos")))
        }
    }

    @Test
    fun textosEmPtEEn() {
        val texts = fixture.getValue("textos").jsonObject
        val reasons = texts.getValue("motivos").jsonObject
        val warnings = texts.getValue("avisos").jsonObject
        for (lang in listOf("pt", "en")) {
            for (reason in ModeReason.entries) {
                assertEquals(reasons.getValue(reason.wireName).jsonObject.text(lang), reason.text(lang))
            }
            for (warning in ModeWarning.entries) {
                assertEquals(warnings.getValue(warning.wireName).jsonObject.text(lang), warning.text(lang))
            }
        }
    }
}
