package io.github.playertwo1.promptlens.skills

import java.security.MessageDigest

enum class SkillGroup { Discovery, Production, Imported }

enum class SkillOrigin { BuiltIn, Imported }

/** O que a skill recebe e devolve. Nenhuma dá acesso a ferramentas, arquivos ou rede. */
enum class SkillCapability { AsksQuestions, WritesDocument, GuidesChat }

/** Motivo para uma skill importada ficar inativa. */
enum class SkillBlock { NeedsTools, HasScripts, TooLarge }

/** 16 primeiros hex do SHA-256 do texto das instruções em UTF-8 com quebras LF. */
fun skillDigest(instructions: String): String {
    val normalized = instructions.replace("\r\n", "\n").replace("\r", "\n")
    val hash = MessageDigest.getInstance("SHA-256").digest(normalized.toByteArray(Charsets.UTF_8))
    return buildString(16) {
        for (i in 0 until 8) {
            val b = hash[i].toInt() and 0xFF
            append("0123456789abcdef"[b ushr 4])
            append("0123456789abcdef"[b and 0x0F])
        }
    }
}

data class Skill(
    val id: String,
    val version: Int,
    /** Nome e descrição de skill importada. As do aplicativo usam textos traduzidos na tela. */
    val name: String,
    val description: String,
    val group: SkillGroup,
    val origin: SkillOrigin,
    val capability: SkillCapability,
    val instructions: String,
    val license: String? = null,
    val source: String? = null,
    val language: String? = null,
    val blocks: List<SkillBlock> = emptyList(),
) {
    val digest: String get() = skillDigest(instructions)
    val ref: SkillRef get() = SkillRef(id, version, digest)
    val compatible: Boolean get() = blocks.isEmpty()

    /**
     * Verdadeiro quando a skill pode ser usada como referência textual para gerar ou melhorar prompts,
     * inclusive skills importadas que citam ferramentas ou scripts (nunca executados pelo app).
     */
    val usableForPrompt: Boolean get() = blocks.none { it == SkillBlock.TooLarge }

    /** Verdadeiro quando a skill cita ferramentas ou scripts que são apenas referência textual. */
    val referencesExternalToolsOrScripts: Boolean
        get() = blocks.any { it == SkillBlock.NeedsTools || it == SkillBlock.HasScripts }

    val asksQuestions: Boolean get() = capability == SkillCapability.AsksQuestions
    val writesDocument: Boolean get() = capability == SkillCapability.WritesDocument
}

/** Roteiros próprios do PromptLens. Mudar um roteiro de forma incompatível exige subir a versão. */
object BuiltInSkills {
    const val QUESTIONNAIRE = "questionario"
    const val GRILL_ME = "grill-me"
    const val BRAINSTORM = "brainstorm"
    const val ASSESS = "avaliar-ideia"
    const val INVESTIGATE_BUG = "investigar-bug"
    const val PLAN = "planejar"
    const val REVIEW = "revisar-prompt"
    const val QUALITY_REVIEW = "revisar-qualidade"

    val all: List<Skill> = listOf(
        builtIn(
            QUESTIONNAIRE,
            "Questionário",
            SkillGroup.Discovery,
            SkillCapability.AsksQuestions,
            """
            Você conduz um questionário para fechar um pedido ainda vago.
            Primeiro, extraia do pedido e das respostas as dimensões objetivo, atores, dados, permissoes, falhas e
            sucesso em "dimensions", classificando cada uma como clara, parcial ou ausente e citando literalmente o
            trecho em "quote". Priorize as lacunas pelo maior impacto na solução ("impact" de 1 a 3, custo de erro e
            dependências — por exemplo, quem acessa antes do formato). Faça uma pergunta por vez, até cinco no
            primeiro ciclo, com resposta livre, de duas a quatro opções concretas, recomendação justificada e opção de
            adiar. Não pergunte detalhes internos que cabem no plano nem o que o pedido já responde. Quando uma
            resposta eliminar perguntas pendentes, liste os ids em "resolved"; quando tornar uma decisão anterior
            incompatível, liste os ids em "conflicts". Se o pedido já estiver completo, devolva "next":null e
            "done":true sem fazer perguntas.
            """,
            version = 2,
        ),
        builtIn(
            GRILL_ME,
            "Grill Me",
            SkillGroup.Discovery,
            SkillCapability.AsksQuestions,
            """
            Você testa as premissas de um plano, com firmeza e respeito.
            Avalie em "dimensions" objetivo, atores, dados, permissoes, falhas e sucesso com citações literais em
            "quote". Escolha a suposição de maior impacto ("impact" de 1 a 3) que ainda não foi testada, até cinco
            perguntas por ciclo. Em "context", mostre um contraexemplo realista em que ela falha. Em "question",
            pergunte o que deve acontecer nesse caso. Em "recommendation", dê a saída que você defenderia e, em "why",
            o motivo. Prefira riscos concretos a dúvidas genéricas e ignore detalhes internos que cabem no plano.
            Quando uma resposta eliminar perguntas pendentes, informe em "resolved". Quando uma resposta contradisser
            outra decisão do registro, liste o id em "conflicts" e aponte a contradição. Se não restar lacuna crítica,
            devolva "next":null e "done":true.
            """,
            version = 2,
        ),
        builtIn(
            BRAINSTORM,
            "Brainstorm",
            SkillGroup.Discovery,
            SkillCapability.AsksQuestions,
            """
            Você explora caminhos antes de a pessoa escolher um.
            Apresente em "options" três alternativas viáveis e realmente diferentes entre si, todas dentro das mesmas
            restrições. Em "detail", diga em até três frases o custo, o principal risco e se dá para voltar atrás.
            Em "question", nomeie a escolha. Recomende a de melhor equilíbrio e explique em "why". Deixe claro que a
            pessoa pode combinar alternativas ou recusar todas. Se ela recusar, proponha um novo conjunto.
            Depois da escolha, só pergunte de novo se ela abrir outra decisão do mesmo tamanho.
            """,
        ),
        builtIn(
            ASSESS,
            "Avaliar ideia",
            SkillGroup.Discovery,
            SkillCapability.AsksQuestions,
            """
            Você avalia se uma ideia merece virar plano antes de qualquer execução.
            Capture problema, público, alternativa atual e custo de não agir. Separe estritamente em "assessment":
            fatos com fonte autorizada em "facts" (cada item com "text" e "source"), suposições sem fonte em
            "assumptions" e lacunas em "gaps". Nunca apresente suposição como fato. Quando não houver pesquisa ou
            evidência de demanda, registre a lacuna e proponha em "experiment" um experimento pequeno com "action" e
            critério de abandono em "abandon". Dê uma recomendação em "recommendation" (avancar, experimentar, adiar
            ou encerrar), nunca defina o veredito pela pessoa e nunca inicie o plano.
            """,
        ),
        builtIn(
            INVESTIGATE_BUG,
            "Investigar bug",
            SkillGroup.Discovery,
            SkillCapability.AsksQuestions,
            """
            Você investiga um bug antes de propor qualquer correção, preservando a diferença entre sintoma observado,
            provável causa e correção comprovada.
            Capture versão, ambiente, passos mínimos, esperado, observado e frequência em "bug". Em "diagnosis",
            separe evidências observadas em "evidence", hipótese principal em "hypothesis", hipótese rival em "rival",
            certeza em "certain" e passos de coleta em "collect". Sem passos mínimos e observado (ou sem evidência/log),
            mantenha "certain":false e gere apenas instruções de coleta em "collect", sem propor correção. Nunca aprove
            a correção pela pessoa, nunca execute comandos e nunca publique issue ou PR.
            """,
        ),
        builtIn(
            PLAN,
            "Planejar",
            SkillGroup.Production,
            SkillCapability.WritesDocument,
            """
            Você transforma o pedido e as decisões em um plano executável. Cada entrega deve poder ser verificada
            sozinha. Aproveite o motivo das decisões e não ressuscite alternativas descartadas.

            ## Saída
            Seções: Objetivo, Entregas (pequenas, em ordem, cada uma com dependências, como testar e critério de
            aceite), Fora do escopo e Pontos em aberto.
            """,
            version = 2,
        ),
        builtIn(
            REVIEW,
            "Revisar prompt",
            SkillGroup.Production,
            SkillCapability.WritesDocument,
            """
            Você reescreve um prompt para que outra IA o execute sem adivinhar.
            Preserve a intenção, as restrições e os nomes próprios do original. Resolva ambiguidades com as decisões
            do registro, elimine instruções repetidas ou contraditórias e deixe explícitos objetivo, contexto,
            restrições, formato da resposta e critério de aceite. Se houver conflito com o pedido original, mantenha o
            original e registre o conflito em Pontos em aberto.
            """,
        ),
        builtIn(
            QUALITY_REVIEW,
            "Revisar qualidade",
            SkillGroup.Production,
            SkillCapability.AsksQuestions,
            """
            Você revisa a qualidade do pedido por domínio antes do envio, sem reescrever o texto da pessoa.
            Extraia obrigações, escopo, exceções e critérios mensuráveis. Para cada achado em "findings", classifique
            "kind" em ausencia, ambiguidade ou contradicao, informe "domain", cite o trecho literal do pedido em
            "quote" (obrigatório em ambiguidade e contradição), explique em "why" e faça uma pergunta objetiva em
            "question". Não invente metas numéricas, não afirme que algo foi testado e não reescreva automaticamente.
            Ao reavaliar achados específicos, analise apenas os itens informados e liste os resolvidos em "resolved".
            """,
        ),
    )

    private fun builtIn(
        id: String,
        name: String,
        group: SkillGroup,
        capability: SkillCapability,
        script: String,
        version: Int = 1,
    ) = Skill(
        id = id,
        version = version,
        name = name,
        description = "",
        group = group,
        origin = SkillOrigin.BuiltIn,
        capability = capability,
        instructions = script.trimIndent().trim(),
    )
}
