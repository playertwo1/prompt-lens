package io.github.playertwo1.promptlens.core.fixtures

import io.github.playertwo1.promptlens.core.TokenEncoding
import io.github.playertwo1.promptlens.core.TokenTreeNode
import io.github.playertwo1.promptlens.core.buildTokenTree
import io.github.playertwo1.promptlens.core.countTokens
import io.github.playertwo1.promptlens.core.fitBudgetWithReport
import io.github.playertwo1.promptlens.core.itemOf
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.boolean
import kotlinx.serialization.json.jsonPrimitive

/** Casos de `tokens.json`: contagem BPE (`o200k_base`/`cl100k_base`), `fitBudgetWithReport` e `buildTokenTree`. */
internal object TokensFixture {
    private fun checkTree(expected: JsonObject, actual: TokenTreeNode, pathPrefix: String) {
        same("$pathPrefix.name", expected.str("name"), actual.name)
        same("$pathPrefix.path", expected.str("path"), actual.path)
        same("$pathPrefix.isDir", expected["isDir"]!!.jsonPrimitive.boolean, actual.isDir)
        same("$pathPrefix.tokens", expected.int("tokens"), actual.tokens)
        same("$pathPrefix.chars", expected.int("chars"), actual.chars)
        same("$pathPrefix.fileCount", expected.int("fileCount"), actual.fileCount)
        val expChildren = expected["children"]?.let { expected.arr("children") } ?: emptyList()
        same("$pathPrefix.children.size", expChildren.size, actual.children.size)
        for ((i, child) in actual.children.withIndex()) {
            checkTree(expChildren[i] as JsonObject, child, "$pathPrefix.children[$i]")
        }
    }

    fun check(root: JsonObject, ctx: FixtureSuite.Ctx) {
        ctx.covers("encodings")
        ctx.covers("default_encoding")
        ctx.case("encodings") {
            val expected = root.arr("encodings").map { it.jsonPrimitive.content }
            same("encodings", expected, TokenEncoding.entries.map { it.wireName })
            same("default_encoding", root.str("default_encoding"), TokenEncoding.DEFAULT.wireName)
        }

        ctx.covers("token_counts")
        for (element in root.arr("token_counts")) {
            val row = element as JsonObject
            val nome = row.str("nome")
            val texto = row.str("texto")
            ctx.case("count/$nome/o200k_base") {
                same("o200k_base", row.int("o200k_base"), countTokens(texto, TokenEncoding.O200kBase))
            }
            ctx.case("count/$nome/cl100k_base") {
                same("cl100k_base", row.int("cl100k_base"), countTokens(texto, TokenEncoding.Cl100kBase))
            }
        }

        ctx.covers("fit_budget_tokens")
        for (element in root.arr("fit_budget_tokens")) {
            val row = element as JsonObject
            val nome = row.str("nome")
            val enc = TokenEncoding.fromWireName(row.str("encoding"))
            val budget = row.int("budget_tokens")
            val entrada = row.arr("entrada").map { item ->
                val obj = item as JsonObject
                itemOf(obj.str("id"), obj.str("kind"), obj.str("id"), obj.str("text"), enc)
            }
            ctx.case("fit_budget/$nome") {
                val res = fitBudgetWithReport(entrada, budget, enc)
                val expKept = row.arr("mantidos")
                same("mantidos.size", expKept.size, res.kept.size)
                for ((i, got) in res.kept.withIndex()) {
                    val exp = expKept[i] as JsonObject
                    same("kept[$i].id", exp.str("id"), got.id)
                    same("kept[$i].content", exp.str("content"), got.content)
                    same("kept[$i].tokens", exp.int("tokens"), got.tokens)
                }
                val expOmitted = row.arr("omitidos")
                same("omitidos.size", expOmitted.size, res.omitted.size)
                for ((i, got) in res.omitted.withIndex()) {
                    val exp = expOmitted[i] as JsonObject
                    same("omitted[$i].id", exp.str("id"), got.id)
                    same("omitted[$i].tokens", exp.int("tokens"), got.tokens)
                }
            }
        }

        ctx.covers("token_tree_entrada")
        ctx.covers("token_tree")
        val treeItems = root.arr("token_tree_entrada").map { item ->
            val obj = item as JsonObject
            itemOf(obj.str("id"), "file", obj.str("label"), obj.str("text"))
        }
        for (element in root.arr("token_tree")) {
            val row = element as JsonObject
            val enc = TokenEncoding.fromWireName(row.str("encoding"))
            val minTokens = row.int("min_tokens")
            ctx.case("token_tree/${enc.wireName}/min_$minTokens") {
                val actual = buildTokenTree(treeItems, enc, minTokens)
                checkTree(row.obj("tree"), actual, "root")
            }
        }
    }
}
