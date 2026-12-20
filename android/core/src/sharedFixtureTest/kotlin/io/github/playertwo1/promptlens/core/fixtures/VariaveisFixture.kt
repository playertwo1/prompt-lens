package io.github.playertwo1.promptlens.core.fixtures

import io.github.playertwo1.promptlens.core.Variables
import io.github.playertwo1.promptlens.core.expand
import io.github.playertwo1.promptlens.core.expandAll
import io.github.playertwo1.promptlens.core.expandStructure
import io.github.playertwo1.promptlens.core.extractCursor
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

/** Casos de `variaveis.json`: expansão de `{{...}}`, cursor, expansão de estrutura. */
internal object VariaveisFixture {
    private const val NAO_PORTADO_GIT =
        "read_branch_fast lê .git/HEAD no sistema de arquivos; fora do porte Kotlin (A2-nucleo §1)"

    /** Variáveis do exemplo do exportador (`variaveis_base`). */
    val BASE = Variables(
        branch = "feat/x",
        workspace = "prompt-lens",
        clipboard = "CLIP",
        date = "2026-12-13",
        time = "14:35",
        datetime = "2026-12-13 14:35",
        selection = "let x = 1;\nlet y = 2;",
    )

    private val CLIPBOARD_RECURSIVO = BASE.copy(clipboard = "{{branch}}")
    private val SEM_VALORES = Variables()

    /** Marcadores `{{...}}` que sobraram numa saída (derivado no exemplo, como no exportador). */
    private fun restantes(texto: String): List<String> {
        val achados = mutableListOf<String>()
        var resto = texto
        while (true) {
            val ini = resto.indexOf("{{")
            if (ini < 0) break
            val depois = resto.substring(ini)
            val fim = depois.indexOf("}}")
            if (fim < 0) break
            achados += depois.substring(0, fim + 2)
            resto = depois.substring(fim + 2)
        }
        return achados
    }

    private fun varsDoCaso(id: String) = when (id) {
        "valor-nao-reexpandido" -> CLIPBOARD_RECURSIVO
        "sem-valores-preserva" -> SEM_VALORES
        else -> BASE
    }

    fun check(root: JsonObject, ctx: FixtureSuite.Ctx) {
        ctx.meta(
            "observacao",
            "nucleo nao tem validador de variaveis obrigatorias; restantes_no_exemplo e derivado no exemplo",
        )

        ctx.covers("expansao")
        for ((i, e) in root.arr("expansao").withIndex()) {
            val o = e.jsonObject
            val id = o.str("id")
            ctx.case("variaveis/expansao/$i/$id") {
                val saida = expand(o.str("entrada"), varsDoCaso(id))
                same("saida", o.str("saida"), saida)
                same(
                    "restantes_no_exemplo",
                    o.arr("restantes_no_exemplo").map { it.jsonPrimitive.content },
                    restantes(saida),
                )
            }
        }

        ctx.covers("cursor")
        for ((i, e) in root.arr("cursor").withIndex()) {
            val o = e.jsonObject
            ctx.case("variaveis/cursor/$i") {
                val (limpo, offset) = extractCursor(o.str("entrada"))
                same("limpo", o.str("limpo"), limpo)
                same("offset_bytes", o.intOrNull("offset_bytes"), offset)
            }
        }

        ctx.covers("expand_all")
        val entradasTodos = listOf("a {{branch}}", "b {{date}}")
        val esperadosTodos = root.arr("expand_all")
        same("quantidade de expand_all", esperadosTodos.size, entradasTodos.size)
        val todos = expandAll(entradasTodos, BASE)
        for ((i, esperado) in esperadosTodos.withIndex()) {
            ctx.case("variaveis/expand_all/$i") {
                same("saida", esperado.jsonPrimitive.content, todos[i])
            }
        }

        ctx.covers("expand_structure")
        ctx.case("variaveis/expand_structure") {
            val e = root.obj("expand_structure")
            val saida = expandStructure(structureFromJson(e.obj("entrada")), BASE)
            same("saida", e.obj("saida"), structureJson(saida))
        }

        ctx.covers("read_branch_fast")
        for (e in root.arr("read_branch_fast")) {
            val caso = e.jsonObject.str("caso")
            ctx.notPorted("read_branch_fast/$caso", NAO_PORTADO_GIT)
        }
    }
}
