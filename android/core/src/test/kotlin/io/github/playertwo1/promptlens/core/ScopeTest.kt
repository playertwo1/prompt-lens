package io.github.playertwo1.promptlens.core

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

class ScopeTest {
    private val doc: JsonObject by lazy {
        val file = listOf(
            File("../../docs/qa/contexto/fixtures/escopo.json"),
            File("docs/qa/contexto/fixtures/escopo.json"),
        ).firstOrNull { it.exists() } ?: error("escopo.json não encontrado")
        Json.parseToJsonElement(file.readText()).jsonObject
    }

    private fun JsonObject.str(key: String): String = getValue(key).jsonPrimitive.content

    private fun JsonObject.strList(key: String): List<String> = getValue(key).jsonArray.map { it.jsonPrimitive.content }

    @Test
    fun casosDaFixtureEscopoBatemNosQuatroModos() {
        val cases = doc.getValue("cases").jsonArray.map { it.jsonObject }
        assertTrue(cases.isNotEmpty())
        for (case in cases) {
            val id = case.str("id")
            val text = case.str("text")
            val defaultLang = case.str("defaultLang")
            val parts = splitScope(text)
            assertEquals("$id requirements", case.strList("requirements"), parts.requirements)
            assertEquals("$id exclusions", case.strList("exclusions"), parts.exclusions)
            assertEquals("$id suggestions", case.strList("suggestions"), parts.suggestions)

            val expected = case.getValue("expected").jsonObject
            for (mode in ScopeMode.entries) {
                assertEquals(
                    "$id mode=${mode.wire}",
                    expected.str(mode.wire),
                    applyScope(text, mode, defaultLang),
                )
            }
        }
    }

    @Test
    fun reaplicarTrocaOBlocoEStripDevolveOriginalExato() {
        val original = "Primeiro rode os testes. Depois corrija o erro; não publique."
        val essencial = applyScope(original, ScopeMode.ESSENCIAL, "pt")
        val expandido = applyScope(essencial, ScopeMode.EXPANDIDO, "pt")
        val esperadoExpandido = applyScope(original, ScopeMode.EXPANDIDO, "pt")
        assertEquals(esperadoExpandido, expandido)
        assertEquals(1, expandido.split("\n\nEscopo: ").size - 1)
        assertEquals(original, stripScope(essencial))
        assertEquals(original, stripScope(expandido))
        assertEquals(original, stripScope(original))
    }

    @Test
    fun blocoEmInglesEContinuacaoCurtaEn() {
        val original = "First run tests. Then fix the bug; don't publish. If possible, update README"
        val parts = splitScope(original)
        assertEquals(listOf("First run tests", "Then fix the bug"), parts.requirements)
        assertEquals(listOf("don't publish"), parts.exclusions)
        assertEquals(listOf("If possible, update README"), parts.suggestions)

        val applied = applyScope(original, ScopeMode.EQUILIBRADO, "en")
        assertTrue(applied.contains("Scope: Balanced"))
        assertTrue(applied.contains("Limits in the request, valid in any scope: \"don't publish\""))
        assertTrue(applied.contains("Keep the requested order."))
        assertEquals(original, stripScope(applied))

        assertTrue(isShortContinuation("go on"))
        assertTrue(isShortContinuation("yes, keep going"))
        assertEquals("yes, keep going", applyScope("yes, keep going", ScopeMode.LIVRE, "en"))
    }

    @Test
    fun crlfPreservadoByteAByteNoApplyEStrip() {
        val original = "Corrija a busca\r\nsem alterar o layout\r\n"
        val parts = splitScope(original)
        assertEquals(listOf("Corrija a busca"), parts.requirements)
        assertEquals(listOf("sem alterar o layout"), parts.exclusions)

        val applied = applyScope(original, ScopeMode.ESSENCIAL, "pt")
        assertTrue(applied.startsWith(original))
        assertEquals(original, stripScope(applied))
    }

    @Test
    fun semDentroDePalavraNaoViraExclusao() {
        val original = "Corrija o sistema semântico da assembleia. Sempre valide o desembolso"
        val parts = splitScope(original)
        assertEquals(
            listOf("Corrija o sistema semântico da assembleia", "Sempre valide o desembolso"),
            parts.requirements,
        )
        assertTrue(parts.exclusions.isEmpty())
        assertFalse(applyScope(original, ScopeMode.ESSENCIAL, "pt").contains("Limites do pedido"))
    }

    @Test
    fun comandoSlashPreservado() {
        val original = "/speckit.plan ajuste o botão sem alterar o tema"
        val parts = splitScope(original)
        assertEquals(listOf("/speckit.plan ajuste o botão"), parts.requirements)
        assertEquals(listOf("sem alterar o tema"), parts.exclusions)

        val applied = applyScope(original, ScopeMode.ESSENCIAL, "pt")
        assertTrue(applied.startsWith(original))
        assertEquals(original, stripScope(applied))
    }

    @Test
    fun stripScopeRemoveMultiplosBlocosEmLoopECrlf() {
        val original = "Ajuste a validação de entrada."
        val once = applyScope(original, ScopeMode.ESSENCIAL, "pt")
        val block = once.removePrefix("$original\n\n")
        val doubled = "$once\r\n\r\n$block"
        assertEquals(original, stripScope(doubled))
        assertEquals(applyScope(original, ScopeMode.EXPANDIDO, "pt"), applyScope(doubled, ScopeMode.EXPANDIDO, "pt"))
    }

    @Test
    fun detectScopeModeIdentifiesAppliedModeInPtAndEn() {
        val original = "Ajuste a validação de entrada."
        assertEquals(null, detectScopeMode(original))
        for (mode in ScopeMode.entries) {
            val pt = applyScope(original, mode, "pt")
            val en = applyScope("Fix input validation.", mode, "en")
            assertEquals(mode, detectScopeMode(pt))
            assertEquals(mode, detectScopeMode(en))
        }
    }

    @Test
    fun applyScopeWithPartsMatchesApplyScope() {
        val original = "Corrija o botão; não mude a cor."
        val parts = splitScope(original)
        for (mode in ScopeMode.entries) {
            assertEquals(
                applyScope(original, mode, "pt"),
                applyScopeWithParts(original, parts, mode, "pt"),
            )
        }
    }
}
