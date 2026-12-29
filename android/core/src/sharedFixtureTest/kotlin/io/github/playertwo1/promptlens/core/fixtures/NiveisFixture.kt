package io.github.playertwo1.promptlens.core.fixtures

import io.github.playertwo1.promptlens.core.ContextLevel
import io.github.playertwo1.promptlens.core.Item
import io.github.playertwo1.promptlens.core.fitBudget
import io.github.playertwo1.promptlens.core.itemOf
import kotlinx.serialization.json.JsonObject

/** Casos de `niveis.json`: enum de níveis, orçamentos e `fitBudget`. */
internal object NiveisFixture {
    private const val NAO_PORTADO_GATHER =
        "ContextEngine::gather (lê arquivos e git do projeto no FS): fora do porte Kotlin (A2-nucleo §1)"

    private fun nivelPorNome(nome: String): ContextLevel = ContextLevel.entries.first { it.wireName == nome }

    private fun wordsForFixture(prefix: String, count: Int): String = (0 until count).joinToString(" ") { "$prefix$it" }

    /** Entradas de `fit_budget`, iguais às do exportador (`orcamento_caso`). */
    private fun entradasFitBudget(caso: String): Pair<Int, List<Item>> = when (caso) {
        "ordem-por-prioridade" -> Pair(
            500,
            listOf(
                itemOf("tree", "tree", "Arvore", wordsForFixture("tree", 20)),
                itemOf("rules:AGENTS.md", "rules", "AGENTS.md", wordsForFixture("rule", 30)),
                itemOf("stack", "stack", "Stack", wordsForFixture("stack", 15)),
            ),
        )
        "corta-com-trimmed" -> Pair(
            250,
            listOf(
                itemOf("stack", "stack", "Stack", wordsForFixture("stack", 40)),
                itemOf("file:a.rs", "file", "a.rs", wordsForFixture("file", 180)),
            ),
        )
        "pula-item-sem-espaco-e-segue" -> Pair(
            160,
            listOf(
                itemOf("stack", "stack", "Stack", wordsForFixture("stack", 60)),
                itemOf("file:b.rs", "file", "b.rs", wordsForFixture("big", 80)),
                itemOf("tree", "tree", "Arvore", "src/ (1)"),
            ),
        )
        "fronteira-exata" -> Pair(
            io.github.playertwo1.promptlens.core.countTokensDefault("hello world"),
            listOf(itemOf("stack", "stack", "Stack", "hello world")),
        )
        "orcamento-zero" -> Pair(0, listOf(itemOf("stack", "stack", "Stack", "abc")))
        else -> error("caso de fit_budget sem entrada: $caso")
    }

    fun check(root: JsonObject, ctx: FixtureSuite.Ctx) {
        ctx.meta("observacao", "trecho_chars/diff_chars são espelhos privados; conferidos com o enum")

        // Níveis reais: o enum (nível, rank, orçamento, arquivos) é portado; itens dependem do gather.
        for (key in listOf("niveis", "sem_projeto", "sem_arquivos_do_projeto", "deep_com_config_mascarado")) {
            ctx.covers(key)
            val entries = if (key == "niveis") {
                root.arr(key).map { it.let { o -> o as JsonObject } }
            } else {
                listOf(root.obj(key))
            }
            for (entrada in entries) {
                val nome = entrada.str("nivel")
                val id = if (key == "niveis") nome else key
                ctx.case("$id/enum") {
                    val nivel = nivelPorNome(nome)
                    same("rank", entrada.int("rank"), nivel.rank)
                    same("orcamento_chars", entrada.int("orcamento_chars"), nivel.budget)
                    same("arquivos_relevantes", entrada.int("arquivos_relevantes"), nivel.relevantFiles)
                }
                ctx.notPorted("$id/itens", NAO_PORTADO_GATHER)
            }
        }

        ctx.covers("orcamento_por_nivel")
        for ((i, element) in root.arr("orcamento_por_nivel").withIndex()) {
            val c = element.let { it as JsonObject }
            ctx.case("orcamento_por_nivel/$i/${c.str("nivel")}") {
                val nivel = nivelPorNome(c.str("nivel"))
                same("chars", c.int("chars"), nivel.budget)
                same("arquivos_relevantes", c.int("arquivos_relevantes"), nivel.relevantFiles)
                same("trecho_chars", c.int("trecho_chars"), nivel.snippetChars)
                same("diff_chars", c.int("diff_chars"), nivel.diffChars)
            }
        }

        ctx.covers("fit_budget")
        for ((i, element) in root.arr("fit_budget").withIndex()) {
            val c = element.let { it as JsonObject }
            val caso = c.str("caso")
            ctx.case("fit_budget/$caso") {
                val (orcamento, itens) = entradasFitBudget(caso)
                same("orcamento", c.int("orcamento"), orcamento)
                val saida = fitBudget(itens, orcamento)
                val esperado = c.arr("saida")
                same("quantidade de itens ($i)", esperado.size, saida.size)
                for ((j, item) in saida.withIndex()) {
                    val e = esperado[j].let { it as JsonObject }
                    same("id", e.str("id"), item.id)
                    same("kind", e.str("kind"), item.kind)
                    same("chars", e.int("chars"), item.chars)
                    same("note", e.strOrNull("note"), item.note)
                    same("content", e.str("content"), item.content)
                }
            }
        }
    }
}
