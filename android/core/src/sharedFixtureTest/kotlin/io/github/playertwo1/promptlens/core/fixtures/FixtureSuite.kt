package io.github.playertwo1.promptlens.core.fixtures

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject

/**
 * Runner compartilhado entre o JVM (`:core:test`) e o emulador (`:app:connectedDebugAndroidTest`).
 *
 * Regras:
 * - cada caso de cada fixture é contado e cai em exatamente um destino: PASS, FAIL ou NÃO PORTADO;
 * - caso não portado vai para uma lista explícita, com motivo; nada é pulado em silêncio;
 * - chave de topo desconhecida numa fixture é falha (fixture nova não passa sem ser tratada);
 * - metadados (`observacao`) não são casos e aparecem como tal no relatório.
 */
object FixtureSuite {
    /** Nomes das fixtures, sem extensão. Ordem fixa para o relatório. */
    val FIXTURES: List<String> = listOf("niveis", "prompts", "quick", "regras", "segredos", "tokens", "variaveis")

    class NotPorted(val fixture: String, val id: String, val reason: String)

    class Report {
        val counts = linkedMapOf<String, IntArray>()
        val failures = mutableListOf<String>()
        val notPorted = mutableListOf<NotPorted>()
        val metadata = mutableListOf<String>()

        internal fun bucket(fixture: String): IntArray = counts.getOrPut(fixture) { IntArray(3) }

        /** Total de casos contados (PASS + FAIL + NÃO PORTADO). */
        fun total(): Int = counts.values.sumOf { it[0] + it[1] + it[2] }

        fun summary(): String = buildString {
            appendLine("fixture        casos  pass  fail  nao_portado")
            for ((name, c) in counts) {
                appendLine(
                    "%-14s %5d %5d %5d %12d".format(name, c[0] + c[1] + c[2], c[0], c[1], c[2]),
                )
            }
            appendLine("total          ${total()}")
            for (np in notPorted) appendLine("NAO PORTADO ${np.fixture}/${np.id}: ${np.reason}")
            for (f in failures) appendLine("FALHA $f")
        }
    }

    /** Contexto de uma fixture: registra casos e a cobertura de chaves de topo. */
    class Ctx internal constructor(val fixture: String, private val report: Report) {
        private val handled = HashSet<String>()
        private val bucket = report.bucket(fixture)

        /** Chave de topo tratada sem ser caso (metadado, documentação da fixture). */
        fun meta(key: String, note: String) {
            handled += key
            report.metadata += "$fixture/$key: $note"
        }

        /** Declara que a chave de topo [key] é coberta pelos casos registrados. */
        fun covers(key: String) {
            handled += key
        }

        /** Executa um caso. Falha de asserção ou exceção vira FAIL com o id do caso. */
        fun case(id: String, block: () -> Unit) {
            try {
                block()
                bucket[0]++
            } catch (e: Throwable) {
                bucket[1]++
                report.failures += "$fixture/$id: ${e.message ?: e::class.java.simpleName}"
            }
        }

        /** Caso que o porte Kotlin não cobre, com o motivo. */
        fun notPorted(id: String, reason: String) {
            bucket[2]++
            report.notPorted += NotPorted(fixture, id, reason)
        }

        internal fun finish(root: JsonObject) {
            for (key in root.keys) {
                if (key !in handled) report.failures += "$fixture: chave de topo nao tratada: $key"
            }
        }
    }

    /** Lê uma fixture pelo nome (`niveis`, `prompts`...) e roda o caso de cada uma. */
    fun run(read: (fileName: String) -> String): Report {
        val report = Report()
        for (name in FIXTURES) {
            val root = Json.parseToJsonElement(read("$name.json")).let { it as JsonObject }
            val ctx = Ctx(name, report)
            when (name) {
                "niveis" -> NiveisFixture.check(root, ctx)
                "prompts" -> PromptsFixture.check(root, ctx)
                "quick" -> QuickFixture.check(root, ctx)
                "regras" -> RegrasFixture.check(root, ctx)
                "segredos" -> SegredosFixture.check(root, ctx)
                "tokens" -> TokensFixture.check(root, ctx)
                "variaveis" -> VariaveisFixture.check(root, ctx)
            }
            ctx.finish(root)
        }
        return report
    }
}

/** Compara o valor esperado (da fixture) com o produzido; a mensagem diz o caso e os dois lados. */
internal fun same(what: String, expected: Any?, actual: Any?) {
    if (expected != actual) {
        throw AssertionError("$what: esperado <$expected>, obtido <$actual>")
    }
}
