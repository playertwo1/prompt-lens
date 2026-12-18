package io.github.playertwo1.promptlens.core.fixtures

import io.github.playertwo1.promptlens.core.MAX_RULES
import io.github.playertwo1.promptlens.core.MAX_RULE_CHARS
import io.github.playertwo1.promptlens.core.MAX_SECTIONS
import io.github.playertwo1.promptlens.core.MAX_STRUCTURES
import io.github.playertwo1.promptlens.core.PROJECT_SCOPE
import io.github.playertwo1.promptlens.core.Rule
import io.github.playertwo1.promptlens.core.SCOPE_CHARS
import io.github.playertwo1.promptlens.core.Style
import io.github.playertwo1.promptlens.core.SystemPromptInput
import io.github.playertwo1.promptlens.core.applicableRules
import io.github.playertwo1.promptlens.core.buildSystemPrompt
import io.github.playertwo1.promptlens.core.builtInStructures
import io.github.playertwo1.promptlens.core.findStructure
import io.github.playertwo1.promptlens.core.projectScope
import io.github.playertwo1.promptlens.core.ruleApplies
import io.github.playertwo1.promptlens.core.sanitizeRules
import io.github.playertwo1.promptlens.core.sanitizeStructures
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

/** Casos de `regras.json`: regras por escopo, estruturas de prompt e o trecho que vai ao sistema. */
internal object RegrasFixture {
    // Entradas do exportador (exportar_fixtures.rs: WORKSPACE, PROJETO_A).
    private const val WORKSPACE = "fixture-ws"
    private const val PROJETO_A = "fixture/proj-a"

    fun check(root: JsonObject, ctx: FixtureSuite.Ctx) {
        ctx.covers("constantes")
        val constantes = root.obj("constantes")
        val inteiros = listOf(
            "MAX_RULES" to MAX_RULES,
            "MAX_RULE_CHARS" to MAX_RULE_CHARS,
            "MAX_STRUCTURES" to MAX_STRUCTURES,
            "MAX_SECTIONS" to MAX_SECTIONS,
            "SCOPE_CHARS" to SCOPE_CHARS,
        )
        for ((nome, valor) in inteiros) {
            ctx.case("regras/constantes/$nome") { same(nome, constantes.int(nome), valor) }
        }
        ctx.case("regras/constantes/PROJECT_SCOPE") {
            same("PROJECT_SCOPE", constantes.str("PROJECT_SCOPE"), PROJECT_SCOPE)
        }

        ctx.covers("cadastradas")
        val cadastradas = root.arr("cadastradas").map { ruleFromJson(it.jsonObject) }
        ctx.case("regras/cadastradas") {
            same("quantidade", root.arr("cadastradas").size, cadastradas.size)
        }

        ctx.covers("aplicaveis")
        for ((i, e) in root.arr("aplicaveis").withIndex()) {
            val o = e.jsonObject
            ctx.case("regras/aplicaveis/$i/${o.str("workspace")}/${o.strOrNull("projeto") ?: "-"}") {
                same(
                    "regras",
                    o.arr("regras").map { it.jsonPrimitive.content },
                    applicableRules(cadastradas, o.str("workspace"), o.strOrNull("projeto")),
                )
            }
        }

        ctx.covers("regra_aplica")
        val aplicam = root.arr("regra_aplica")
        same("quantidade de regra_aplica", aplicam.size, cadastradas.size)
        for ((i, e) in aplicam.withIndex()) {
            val o = e.jsonObject
            ctx.case("regras/regra_aplica/$i/${o.str("id")}") {
                val regra = cadastradas[i]
                same("id", o.str("id"), regra.id)
                same("escopo", o.str("escopo"), regra.scope)
                same("aplica_projeto_a", o.bool("aplica_projeto_a"), ruleApplies(regra, WORKSPACE, PROJETO_A))
            }
        }

        ctx.covers("escopo_projeto")
        val escopo = root.obj("escopo_projeto")
        ctx.case("regras/escopo_projeto/curto") {
            same("curto", escopo.str("curto"), projectScope(PROJETO_A))
        }
        ctx.case("regras/escopo_projeto/longo_tamanho") {
            val longo = projectScope("c".repeat(300))
            same("longo_tamanho", escopo.int("longo_tamanho"), longo.codePointCount(0, longo.length))
        }

        ctx.covers("sanitizar_regras")
        val sanitizar = root.obj("sanitizar_regras")
        val entrada = cadastradas + listOf(
            Rule(
                id = "longa",
                text = "  " + "a".repeat(MAX_RULE_CHARS + 100) + "  ",
                scope = "e".repeat(SCOPE_CHARS + 50),
                enabled = true,
            ),
            Rule(id = "", text = "sem id", scope = "", enabled = true),
        )
        val tamanhos = sanitizar.arr("entrada_tamanhos")
        same("quantidade de entrada_tamanhos", tamanhos.size, entrada.size)
        for ((i, e) in tamanhos.withIndex()) {
            val o = e.jsonObject
            ctx.case("regras/sanitizar_regras/entrada/$i/${o.str("id")}") {
                val r = entrada[i]
                same("id", o.str("id"), r.id)
                same("texto_chars", o.int("texto_chars"), r.text.let { it.codePointCount(0, it.length) })
                same("escopo_chars", o.int("escopo_chars"), r.scope.let { it.codePointCount(0, it.length) })
            }
        }
        ctx.case("regras/sanitizar_regras/saida") {
            same(
                "saida",
                sanitizar.arr("saida").map { ruleFromJson(it.jsonObject) },
                sanitizeRules(entrada),
            )
        }

        ctx.covers("estruturas_embutidas")
        checkEstruturas(root.arr("estruturas_embutidas"), builtInStructures(), "embutidas", ctx)

        ctx.covers("estruturas_entrada")
        val estruturasEntrada = root.arr("estruturas_entrada").map { structureFromJson(it.jsonObject) }

        ctx.covers("estruturas_sanitizadas")
        val sanitizadas = sanitizeStructures(estruturasEntrada)
        checkEstruturas(root.arr("estruturas_sanitizadas"), sanitizadas, "sanitizadas", ctx)

        ctx.covers("buscar_estrutura")
        for ((i, e) in root.arr("buscar_estrutura").withIndex()) {
            val o = e.jsonObject
            ctx.case("regras/buscar_estrutura/$i/${o.str("id")}") {
                same(
                    "resultado",
                    o.getValue("resultado"),
                    structureJson(findStructure(o.str("id"), sanitizadas)),
                )
            }
        }

        ctx.covers("trecho_regras_no_sistema")
        ctx.case("regras/trecho_regras_no_sistema") {
            val aplicadas = applicableRules(cadastradas, WORKSPACE, PROJETO_A)
            val sistema = buildSystemPrompt(
                SystemPromptInput(style = Style.BALANCED, requestForLang = "corrigir o login", rules = aplicadas),
            )
            val inicio = sistema.indexOf("Rules from the user")
            val trecho = if (inicio >= 0) sistema.substring(inicio) else ""
            same("trecho", root.str("trecho_regras_no_sistema"), trecho)
        }
    }

    private fun checkEstruturas(
        esperadas: kotlinx.serialization.json.JsonArray,
        obtidas: List<io.github.playertwo1.promptlens.core.Structure>,
        nome: String,
        ctx: FixtureSuite.Ctx,
    ) {
        ctx.case("regras/estruturas_$nome/quantidade") {
            same("quantidade", esperadas.size, obtidas.size)
        }
        for ((i, e) in esperadas.withIndex()) {
            if (i >= obtidas.size) break
            ctx.case("regras/estruturas_$nome/$i") {
                same("estrutura", e, structureJson(obtidas[i]))
            }
        }
    }
}
