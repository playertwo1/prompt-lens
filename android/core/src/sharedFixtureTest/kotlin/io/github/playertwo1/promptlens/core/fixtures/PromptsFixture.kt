package io.github.playertwo1.promptlens.core.fixtures

import io.github.playertwo1.promptlens.core.BASE_PROMPT
import io.github.playertwo1.promptlens.core.Capability
import io.github.playertwo1.promptlens.core.ContextBlock
import io.github.playertwo1.promptlens.core.EnhanceParams
import io.github.playertwo1.promptlens.core.OptimizationTarget
import io.github.playertwo1.promptlens.core.Rule
import io.github.playertwo1.promptlens.core.SYSTEM_BASE_PROMPT
import io.github.playertwo1.promptlens.core.Structure
import io.github.playertwo1.promptlens.core.Style
import io.github.playertwo1.promptlens.core.SystemPromptInput
import io.github.playertwo1.promptlens.core.applicableRules
import io.github.playertwo1.promptlens.core.asMaterial
import io.github.playertwo1.promptlens.core.buildEnhanceInput
import io.github.playertwo1.promptlens.core.buildSystemPrompt
import io.github.playertwo1.promptlens.core.detectLanguage
import io.github.playertwo1.promptlens.core.escapeAttr
import io.github.playertwo1.promptlens.core.findStructure
import io.github.playertwo1.promptlens.core.finishContinuationOutput
import io.github.playertwo1.promptlens.core.finishOutput
import io.github.playertwo1.promptlens.core.isBareCommand
import io.github.playertwo1.promptlens.core.itemOf
import io.github.playertwo1.promptlens.core.languageName
import io.github.playertwo1.promptlens.core.plainlyNotEnglish
import io.github.playertwo1.promptlens.core.priority
import io.github.playertwo1.promptlens.core.splitLeadCommand
import io.github.playertwo1.promptlens.core.stitchContinuation
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonPrimitive

/** Casos de `prompts.json`: montagem do sistema/usuário, comandos, saídas do modelo, costura. */
internal object PromptsFixture {
    /** Contexto rico do exemplo do exportador (`contexto_exemplo`). */
    private fun contextoRico(): ContextBlock = ContextBlock(
        items = listOf(
            itemOf("stack", "stack", "Stack & commands", "Rust 2024; teste: cargo test --locked"),
            itemOf("rules:AGENTS.md", "rules", "AGENTS.md", "Nao use emojis."),
            itemOf("file:src/login.rs", "file", "src/login.rs", "pub fn entrar() {}").copy(note = "keyword match"),
        ),
        capabilities = listOf(
            Capability(
                kind = "skill",
                name = "tdd",
                trigger = "/tdd",
                description = "Desenvolvimento guiado por testes",
                path = ".claude/skills/tdd/SKILL.md",
                priority = 0,
                personal = false,
            ),
        ),
    )

    /** Contexto só com catálogo de skills (`ctx_skills` do exportador). */
    private fun contextoSkills(): ContextBlock = ContextBlock(
        items = listOf(itemOf("skills", "skills", "Skills", "- tdd\n- review")),
    )

    /** Contexto do exportador escolhido pelo caso (ver `caso_prompt` / `prompts_json`). */
    private fun contextoDoCaso(id: String, saida: String): ContextBlock = when (id) {
        "comando-conhecido", "bypass-so-comando", "system-padrao" -> contextoRico()
        "catalogo-skills-sem-comando" -> contextoSkills()
        "refinamento", "continuacao", "arquivo-anexado",
        "system-conciso", "system-estrutura-custom", "system-refinamento", "system-continuacao",
        -> ContextBlock()
        else -> if (saida == "en") contextoRico() else ContextBlock()
    }

    fun check(root: JsonObject, ctx: FixtureSuite.Ctx) {
        ctx.meta("observacao", "texto do exportador, sem caso")

        ctx.covers("base")
        ctx.case("base") { same("BASE", root.str("base"), BASE_PROMPT) }

        ctx.covers("system_base")
        ctx.case("system_base") { same("SYSTEM_BASE", root.str("system_base"), SYSTEM_BASE_PROMPT) }

        ctx.covers("casos")
        for (element in root.arr("casos")) {
            val c = element.let { it as JsonObject }
            val id = c.str("id")
            ctx.case("casos/$id") { checkCaso(c, id) }
        }

        ctx.covers("trecho_regras_do_sistema")
        ctx.case("trecho_regras_do_sistema") {
            val regras = applicableRules(regrasExemplo(), "fixture-ws", "fixture/proj-a")
            val sistema = buildSystemPrompt(
                SystemPromptInput(
                    style = Style.BUGFIX,
                    agent = "codex",
                    activeCommand = "/tdd",
                    requestForLang = "fix the login",
                    custom = "Seja breve.",
                    rules = regras,
                ),
            )
            val trecho = sistema.substring(sistema.indexOf("Custom instructions"))
            same("trecho", root.str("trecho_regras_do_sistema"), trecho)
        }

        ctx.covers("idiomas_detectados")
        for (element in root.arr("idiomas_detectados")) {
            val c = element.let { it as JsonObject }
            ctx.case("idiomas_detectados/${c.str("texto")}") {
                same("idioma", c.strOrNull("idioma"), detectLanguage(c.str("texto")))
                same("claramente_nao_ingles", c.bool("claramente_nao_ingles"), plainlyNotEnglish(c.str("texto")))
            }
        }

        ctx.covers("nomes_de_idioma")
        for (element in root.arr("nomes_de_idioma")) {
            val c = element.let { it as JsonObject }
            ctx.case("nomes_de_idioma/${c.str("codigo")}") {
                same("nome", c.strOrNull("nome"), languageName(c.str("codigo")))
            }
        }

        ctx.covers("comandos")
        for (element in root.arr("comandos")) {
            val c = element.let { it as JsonObject }
            ctx.case("comandos/${c.str("texto")}") {
                val conhecidos = c.arr("conhecidos").map { it.jsonPrimitive.content }
                val lead = splitLeadCommand(c.str("texto"), conhecidos, c.bool("lista_lida"))
                same("comando", c.strOrNull("comando"), lead?.command)
                same("resto", c.strOrNull("resto"), lead?.rest)
                same("so_comando", c.bool("so_comando"), isBareCommand(c.str("texto"), conhecidos))
            }
        }

        ctx.covers("saidas_do_modelo")
        for ((i, element) in root.arr("saidas_do_modelo").withIndex()) {
            val c = element.let { it as JsonObject }
            ctx.case("saidas_do_modelo/$i") {
                same("resultado", c.strOrNull("resultado"), finishOutput(c.str("bruto"), c.strOrNull("comando")))
            }
        }

        ctx.covers("continuacoes")
        for ((i, element) in root.arr("continuacoes").withIndex()) {
            val c = element.let { it as JsonObject }
            ctx.case("continuacoes/$i") {
                same(
                    "resultado",
                    c.strOrNull("resultado"),
                    finishContinuationOutput(c.str("prefixo"), c.str("sufixo"), c.strOrNull("comando")),
                )
            }
        }

        ctx.covers("costura")
        for ((i, element) in root.arr("costura").withIndex()) {
            val c = element.let { it as JsonObject }
            ctx.case("costura/$i") {
                same("resultado", c.str("resultado"), stitchContinuation(c.str("prefixo"), c.str("sufixo")))
            }
        }

        ctx.covers("neutralizacao_material")
        for ((i, element) in root.arr("neutralizacao_material").withIndex()) {
            val c = element.let { it as JsonObject }
            ctx.case("neutralizacao_material/$i") { same("saida", c.str("saida"), asMaterial(c.str("entrada"))) }
        }

        ctx.covers("escape_atributo")
        for ((i, element) in root.arr("escape_atributo").withIndex()) {
            val c = element.let { it as JsonObject }
            ctx.case("escape_atributo/$i") { same("saida", c.str("saida"), escapeAttr(c.str("entrada"))) }
        }

        ctx.covers("prioridade_por_kind")
        for (element in root.arr("prioridade_por_kind")) {
            val c = element.let { it as JsonObject }
            ctx.case("prioridade_por_kind/${c.str("kind")}") {
                same("prioridade", c.int("prioridade"), priority(c.str("kind")))
            }
        }
    }

    /** Reconstrói os parâmetros do exportador a partir dos campos do caso e confere cada saída. */
    private fun checkCaso(c: JsonObject, id: String) {
        val saida = c.str("idioma_saida")
        val target = OptimizationTarget.parse(c.strOrNull("alvo")) ?: OptimizationTarget.USER_PROMPT
        val ctxBlock = contextoDoCaso(id, saida)
        val structureId = c.strOrNull("estrutura")
        val structure: Structure? = structureId?.let { sid ->
            findStructure(sid, emptyList()) ?: c["estrutura_secoes"]
                ?.let { el -> if (el is kotlinx.serialization.json.JsonArray) el else null }
                ?.let { arr ->
                    Structure(
                        id = sid,
                        label = sid,
                        sections = arr.map { it.jsonPrimitive.content },
                    )
                }
        }
        val params = EnhanceParams(
            prompt = c.str("texto"),
            target = target,
            style = Style.parse(c.str("estilo")) ?: error("estilo desconhecido"),
            structure = structure,
            agent = c.strOrNull("agente"),
            outputLanguage = saida,
            customInstructions = c.str("instrucoes_personalizadas"),
            rules = c.arr("regras").map { it.jsonPrimitive.content },
            context = ctxBlock,
            otherFiles = if (id == "arquivo-anexado") listOf("docs/print.txt") else emptyList(),
            priorResult = c.strOrNull("resposta_anterior"),
            refinement = c.strOrNull("refinamento"),
            continuation = c.bool("continuacao"),
        )
        same("lista_comandos_lida", c.bool("lista_comandos_lida"), params.listRead)
        val input = buildEnhanceInput(params)
        same("comando_ativo", c.strOrNull("comando_ativo"), input.activeCommand)
        same("requisicao", c.str("requisicao"), input.request)
        same("bypass", c.strOrNull("bypass"), input.bypass)
        same("prefixo_continuacao", c.strOrNull("prefixo_continuacao"), input.continuationPrefix)
        val sufixo = c.strOrNull("system_sufixo")
        if (sufixo == null) {
            same("bypass presente quando nao ha sistema", true, input.bypass != null)
        } else {
            val expectedBase = when (target) {
                OptimizationTarget.USER_PROMPT -> BASE_PROMPT
                OptimizationTarget.SYSTEM_PROMPT -> SYSTEM_BASE_PROMPT
            }
            same("system = base + sufixo", expectedBase + "\n\n" + sufixo, input.system)
        }
        same("user", c.str("user"), input.user)
    }

    /** Regras do exportador (`regras_exemplo`): entrada de `applicable_rules` e de `trecho`. */
    internal fun regrasExemplo(): List<Rule> {
        fun r(id: String, texto: String, escopo: String, ativa: Boolean) = Rule(id = id, text = texto, scope = escopo, enabled = ativa)
        return listOf(
            r("r1", "Responda em portugues.", "", true),
            r("r2", "Use cargo test --locked antes de concluir.", "project:fixture/proj-a", true),
            r("r3", "Nao toque em android/.", "project:fixture/proj-b", true),
            r("r4", "Sem emojis.", "fixture-ws", true),
            r("r5", "Regra desativada.", "", false),
            r("r6", "   ", "", true),
            r("r7", "Regra global sem escopo.", "", true),
        )
    }
}
