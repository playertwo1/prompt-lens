package io.github.playertwo1.promptlens.core.fixtures

import io.github.playertwo1.promptlens.core.RedactionReport
import io.github.playertwo1.promptlens.core.containsRedactionMarker
import io.github.playertwo1.promptlens.core.containsSecret
import io.github.playertwo1.promptlens.core.isConfigFile
import io.github.playertwo1.promptlens.core.redactAttachmentDetailed
import io.github.playertwo1.promptlens.core.redactCodeWithEntries
import io.github.playertwo1.promptlens.core.redactFileWithEntries
import io.github.playertwo1.promptlens.core.redactSecretsDetailed
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

/** Casos de `segredos.json`: mascaramento por modo (tipado, código, anexo, arquivo) e marcas. */
internal object SegredosFixture {

    /** Compara um relatório com o bloco esperado: texto, contagem e entradas nomeadas. */
    private fun checkReport(what: String, esperado: JsonObject, obtido: RedactionReport) {
        same("$what.saida", esperado.str("saida"), obtido.text)
        same("$what.contagem", esperado.int("contagem"), obtido.count)
        val entradas = esperado.arr("entradas")
        same("$what.entradas (quantidade)", entradas.size, obtido.entries.size)
        for ((i, e) in entradas.withIndex()) {
            val eo = e.jsonObject
            val real = obtido.entries[i]
            same("$what.entradas[$i].rotulo", eo.str("rotulo"), real.label)
            same("$what.entradas[$i].marcador", eo.str("marcador"), real.placeholder)
            same("$what.entradas[$i].contagem", eo.int("contagem"), real.count)
        }
    }

    fun check(root: JsonObject, ctx: FixtureSuite.Ctx) {
        ctx.meta("observacao", "entrada = concatenacao de entrada_partes; nenhum token inteiro e gravado")

        ctx.covers("casos")
        for ((i, e) in root.arr("casos").withIndex()) {
            val c = e.jsonObject
            val arquivo = c.str("arquivo")
            ctx.case("segredos/casos/$i/${c.str("id")}") {
                val entrada = c.arr("entrada_partes").joinToString("") { it.jsonPrimitive.content }
                same("contem_segredo", c.bool("contem_segredo"), containsSecret(entrada))
                checkReport("tipada", c.obj("tipada"), redactSecretsDetailed(entrada))
                checkReport("codigo", c.obj("codigo"), redactCodeWithEntries(entrada))
                checkReport("anexo_saida", c.obj("anexo_saida"), redactAttachmentDetailed(arquivo, entrada))
                checkReport("arquivo_saida", c.obj("arquivo_saida"), redactFileWithEntries(arquivo, entrada))
            }
        }

        ctx.covers("arquivos_config")
        for ((i, e) in root.arr("arquivos_config").withIndex()) {
            val o = e.jsonObject
            ctx.case("segredos/arquivos_config/$i/${o.str("nome")}") {
                same("config", o.bool("config"), isConfigFile(o.str("nome")))
            }
        }

        ctx.covers("marcas_existentes")
        for ((i, e) in root.arr("marcas_existentes").withIndex()) {
            val o = e.jsonObject
            ctx.case("segredos/marcas_existentes/$i") {
                same("tem_marca", o.bool("tem_marca"), containsRedactionMarker(o.str("texto")))
            }
        }
    }
}
