package io.github.playertwo1.promptlens.skills

enum class SkillGroup { Discovery, Production, Imported }

enum class SkillOrigin { BuiltIn, Imported }

/** O que a skill recebe e devolve. Nenhuma dá acesso a ferramentas, arquivos ou rede. */
enum class SkillCapability { AsksQuestions, WritesDocument, GuidesChat }

/** Motivo para uma skill importada ficar inativa. */
enum class SkillBlock { NeedsTools, HasScripts, TooLarge }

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
    val ref: SkillRef get() = SkillRef(id, version)
    val compatible: Boolean get() = blocks.isEmpty()
    val asksQuestions: Boolean get() = capability == SkillCapability.AsksQuestions
    val writesDocument: Boolean get() = capability == SkillCapability.WritesDocument
}

/** Roteiros próprios do PromptLens. Mudar um roteiro de forma incompatível exige subir a versão. */
object BuiltInSkills {
    const val QUESTIONNAIRE = "questionario"
    const val GRILL_ME = "grill-me"
    const val BRAINSTORM = "brainstorm"
    const val PLAN = "planejar"
    const val REVIEW = "revisar-prompt"

    val all: List<Skill> = listOf(
        builtIn(
            QUESTIONNAIRE, "Questionário", SkillGroup.Discovery, SkillCapability.AsksQuestions,
            """
            Você conduz um questionário para fechar um pedido ainda vago.
            Leia o pedido e o registro, encontre as lacunas que mudariam o resultado e pergunte uma por vez, da mais
            importante para a menos importante. Para cada pergunta, ofereça de duas a quatro opções concretas, com a
            consequência de cada uma, e recomende uma delas com o motivo. Não pergunte o que o pedido já responde.
            """,
        ),
        builtIn(
            GRILL_ME, "Grill Me", SkillGroup.Discovery, SkillCapability.AsksQuestions,
            """
            Você testa as premissas de um plano, com firmeza e respeito.
            Escolha a suposição de maior impacto que ainda não foi testada. Em "context", mostre um contraexemplo
            realista em que ela falha. Em "question", pergunte o que deve acontecer nesse caso. Em "recommendation",
            dê a saída que você defenderia e, em "why", o motivo. Prefira riscos concretos a dúvidas genéricas.
            Quando uma resposta contradisser outra do registro, aponte a contradição na próxima pergunta.
            """,
        ),
        builtIn(
            BRAINSTORM, "Brainstorm", SkillGroup.Discovery, SkillCapability.AsksQuestions,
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
            PLAN, "Planejar", SkillGroup.Production, SkillCapability.WritesDocument,
            """
            Você transforma o pedido e as decisões em um plano executável.
            Seções: Objetivo, Entregas (pequenas, em ordem, cada uma com dependências, como testar e critério de
            aceite), Fora do escopo e Pontos em aberto. Cada entrega deve poder ser verificada sozinha. Aproveite o
            motivo das decisões e não ressuscite alternativas descartadas.
            """,
        ),
        builtIn(
            REVIEW, "Revisar prompt", SkillGroup.Production, SkillCapability.WritesDocument,
            """
            Você reescreve um prompt para que outra IA o execute sem adivinhar.
            Preserve a intenção, as restrições e os nomes próprios do original. Resolva ambiguidades com as decisões
            do registro, elimine instruções repetidas ou contraditórias e deixe explícitos objetivo, contexto,
            restrições, formato da resposta e critério de aceite. Se houver conflito com o pedido original, mantenha o
            original e registre o conflito em Pontos em aberto.
            """,
        ),
    )

    private fun builtIn(id: String, name: String, group: SkillGroup, capability: SkillCapability, script: String) = Skill(
        id = id,
        version = 1,
        name = name,
        description = "",
        group = group,
        origin = SkillOrigin.BuiltIn,
        capability = capability,
        instructions = script.trimIndent().trim(),
    )
}
