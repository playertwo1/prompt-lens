package io.github.playertwo1.promptlens.core.fixtures

import io.github.playertwo1.promptlens.core.DeliveryMode
import io.github.playertwo1.promptlens.core.MAX_QUICK_FOLDERS
import io.github.playertwo1.promptlens.core.MAX_QUICK_NAME_CHARS
import io.github.playertwo1.promptlens.core.MAX_QUICK_PROMPTS
import io.github.playertwo1.promptlens.core.MAX_QUICK_TEXT_CHARS
import io.github.playertwo1.promptlens.core.MAX_QUICK_TITLE_CHARS
import io.github.playertwo1.promptlens.core.MAX_QUICK_TRIGGER_CHARS
import io.github.playertwo1.promptlens.core.QuickPrompt
import io.github.playertwo1.promptlens.core.QuickScope
import io.github.playertwo1.promptlens.core.SLOT_COUNT
import io.github.playertwo1.promptlens.core.StarterLanguage
import io.github.playertwo1.promptlens.core.TriggerToken
import io.github.playertwo1.promptlens.core.appendToDraft
import io.github.playertwo1.promptlens.core.assignSlot
import io.github.playertwo1.promptlens.core.extractTrailingTriggerToken
import io.github.playertwo1.promptlens.core.matchInlineTriggers
import io.github.playertwo1.promptlens.core.mergeStarterPack
import io.github.playertwo1.promptlens.core.replaceTriggerToken
import io.github.playertwo1.promptlens.core.resolveSlots
import io.github.playertwo1.promptlens.core.runQuick
import io.github.playertwo1.promptlens.core.sanitizeLibrary
import io.github.playertwo1.promptlens.core.sanitizeTrigger
import io.github.playertwo1.promptlens.core.starterPack
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

/** Casos de `quick.json`: gatilhos, biblioteca, slots, atribuição, execução, pacotes e gatilho inline. */
internal object QuickFixture {
    private const val AGORA = 1_700_000_000L
    private const val PROJETO_A = "fixture/proj-a"

    private fun modoWire(mode: DeliveryMode): String = if (mode == DeliveryMode.SEND) "send" else "insert"

    private fun idsDosSlots(arr: JsonArray): List<String?> = arr.map { if (it is JsonNull) null else it.jsonPrimitive.content }

    private fun codePoints(s: String): Int = s.codePointCount(0, s.length)

    fun check(root: JsonObject, ctx: FixtureSuite.Ctx) {
        ctx.covers("constantes")
        val constantes = root.obj("constantes")
        val esperados = listOf(
            "SLOT_COUNT" to SLOT_COUNT,
            "MAX_QUICK_PROMPTS" to MAX_QUICK_PROMPTS,
            "MAX_QUICK_FOLDERS" to MAX_QUICK_FOLDERS,
            "MAX_QUICK_TITLE_CHARS" to MAX_QUICK_TITLE_CHARS,
            "MAX_QUICK_NAME_CHARS" to MAX_QUICK_NAME_CHARS,
            "MAX_QUICK_TEXT_CHARS" to MAX_QUICK_TEXT_CHARS,
            "MAX_QUICK_TRIGGER_CHARS" to MAX_QUICK_TRIGGER_CHARS,
        )
        for ((nome, valor) in esperados) {
            ctx.case("quick/constantes/$nome") { same(nome, constantes.int(nome), valor) }
        }

        ctx.covers("gatilhos")
        for ((i, e) in root.arr("gatilhos").withIndex()) {
            val c = e.jsonObject
            ctx.case("quick/gatilhos/$i") {
                same("saida de '${c.str("entrada")}'", c.strOrNull("saida"), sanitizeTrigger(c.str("entrada")))
            }
        }

        ctx.covers("gatilho_longo_tamanho")
        ctx.case("quick/gatilho_longo_tamanho") {
            val longo = "a".repeat(MAX_QUICK_TRIGGER_CHARS + 10)
            same("tamanho", root.int("gatilho_longo_tamanho"), sanitizeTrigger(longo)?.let(::codePoints))
        }

        ctx.covers("biblioteca_entrada")
        ctx.covers("biblioteca_saida")
        val esperadaSaida = root.obj("biblioteca_saida")
        val biblioteca = sanitizeLibrary(libraryFromJson(root.obj("biblioteca_entrada")))
        val saidaReal = libraryJson(biblioteca)
        ctx.case("quick/biblioteca_saida/pastas") {
            same("folders", esperadaSaida.getValue("folders"), saidaReal.getValue("folders"))
        }
        ctx.case("quick/biblioteca_saida/snippets") {
            same("prompts", esperadaSaida.getValue("prompts"), saidaReal.getValue("prompts"))
        }

        ctx.covers("slots_global")
        ctx.case("quick/slots_global") {
            same("slots", idsDosSlots(root.arr("slots_global")), resolveSlots(biblioteca.prompts, null).map { it?.id })
        }
        ctx.covers("slots_projeto_a")
        ctx.case("quick/slots_projeto_a") {
            same(
                "slots",
                idsDosSlots(root.arr("slots_projeto_a")),
                resolveSlots(biblioteca.prompts, PROJETO_A).map { it?.id },
            )
        }

        ctx.covers("atribuicao")
        val prompts = mutableListOf(
            QuickPrompt(id = "x", title = "X", text = "texto x", pinSlot = 2, updatedAt = AGORA),
            QuickPrompt(id = "y", title = "Y", text = "texto y", updatedAt = AGORA),
            QuickPrompt(
                id = "z",
                title = "Z",
                text = "texto z",
                scope = QuickScope.project(PROJETO_A),
                pinSlot = 2,
                updatedAt = AGORA,
            ),
        )
        val passos: List<Pair<String, () -> Boolean>> = listOf(
            "fixar y no slot 2 (global)" to { assignSlot(prompts, "y", 2, AGORA + 1) },
            "slot 9 invalido" to { assignSlot(prompts, "y", 9, AGORA + 2) },
            "id inexistente" to { assignSlot(prompts, "nao-existe", 4, AGORA + 3) },
            "desafixar y" to { assignSlot(prompts, "y", null, AGORA + 4) },
        )
        val esperadosPassos = root.arr("atribuicao")
        for ((i, passo) in passos.withIndex()) {
            val esperado = esperadosPassos[i].jsonObject
            ctx.case("quick/atribuicao/${passo.first}") {
                same("acao", esperado.str("acao"), passo.first)
                val ok = passo.second()
                same("ok", esperado.bool("ok"), ok)
                val pinsEsperados = esperado.arr("pins").map { p ->
                    p.jsonObject.str("id") to p.jsonObject.intOrNull("slot")
                }
                same("pins", pinsEsperados, prompts.map { it.id to it.pinSlot })
            }
        }
        same("quantidade de passos", esperadosPassos.size, passos.size)

        ctx.covers("executar")
        val executar = root.obj("executar")
        val vars = VariaveisFixture.BASE
        ctx.case("quick/executar/insert") {
            val r = runQuick(
                QuickPrompt(
                    id = "r1",
                    title = "Run",
                    text = "Branch {{branch}} em {{workspace}}: {{clipboard}} {{nao_existe}}",
                    updatedAt = AGORA,
                ),
                vars,
            )
            same("insert_texto", executar.str("insert_texto"), r.text)
            same("insert_modo", executar.str("insert_modo"), modoWire(r.mode))
        }
        ctx.case("quick/executar/send") {
            val r = runQuick(
                QuickPrompt(
                    id = "r2",
                    title = "Run send",
                    text = "Enviar {{date}} {{ Time }}",
                    deliveryMode = DeliveryMode.SEND,
                    updatedAt = AGORA,
                ),
                vars,
            )
            same("send_texto", executar.str("send_texto"), r.text)
            same("send_modo", executar.str("send_modo"), modoWire(r.mode))
        }

        ctx.covers("pacote_inicial_pt")
        ctx.case("quick/pacote_inicial_pt") {
            same("pacote", root.obj("pacote_inicial_pt"), libraryJson(starterPack(StarterLanguage.PT_BR, AGORA)))
        }
        ctx.covers("pacote_inicial_en")
        ctx.case("quick/pacote_inicial_en") {
            same("pacote", root.obj("pacote_inicial_en"), libraryJson(starterPack(StarterLanguage.EN, AGORA)))
        }
        ctx.covers("mesclar_pacote_en")
        ctx.case("quick/mesclar_pacote_en") {
            same(
                "biblioteca mesclada",
                root.obj("mesclar_pacote_en"),
                libraryJson(mergeStarterPack(biblioteca, StarterLanguage.EN, AGORA)),
            )
        }

        ctx.covers("gatilho_inline")
        checkGatilhoInline(root.obj("gatilho_inline"), biblioteca.prompts, ctx)
    }

    private fun checkGatilhoInline(g: JsonObject, prompts: List<QuickPrompt>, ctx: FixtureSuite.Ctx) {
        val rascunho = g.str("rascunho")
        val token: TriggerToken? = extractTrailingTriggerToken(rascunho)

        ctx.case("quick/gatilho_inline/token") {
            val obtido: JsonElement = token?.let {
                jObj("token" to jStr(it.token), "inicio" to jInt(it.startByte), "fim" to jInt(it.endByte))
            } ?: JsonNull
            same("token", g.getValue("token"), obtido)
        }

        ctx.case("quick/gatilho_inline/busca") {
            val achado = matchInlineTriggers(prompts, PROJETO_A, rascunho)
            val obtido: JsonElement = achado?.let {
                jObj(
                    "token" to jStr(it.token),
                    "faixa" to JsonArray(listOf(jInt(it.startByte), jInt(it.endByte))),
                    "casos" to JsonArray(
                        it.matches.map { m ->
                            jObj(
                                "id" to jStr(m.prompt.id),
                                "gatilho" to jStr(m.trigger),
                                "exato" to jBool(m.exact),
                            )
                        },
                    ),
                )
            } ?: JsonNull
            same("busca", g.getValue("busca"), obtido)
        }

        ctx.case("quick/gatilho_inline/substituir_faixa_do_token") {
            val t = requireNotNull(token) { "rascunho sem token final" }
            val (texto, cursor) = replaceTriggerToken(rascunho, t.startByte, t.endByte, "texto {{cursor}} fim")
            val esperado = g.arr("substituir_faixa_do_token")
            same("texto", esperado[0].jsonPrimitive.content, texto)
            same("cursor", esperado[1].jsonPrimitive.content.toInt(), cursor)
        }

        ctx.case("quick/gatilho_inline/anexar") {
            same("anexar", g.str("anexar"), appendToDraft("rascunho atual", "trecho"))
        }
        ctx.case("quick/gatilho_inline/anexar_rascunho_vazio") {
            same("anexar_rascunho_vazio", g.str("anexar_rascunho_vazio"), appendToDraft("   ", "trecho"))
        }
    }
}
