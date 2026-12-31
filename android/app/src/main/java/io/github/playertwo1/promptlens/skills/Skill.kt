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

/** Forma de uso e ativação de uma skill. Nenhum metadado concede permissões de ferramenta. */
enum class SkillUsageForm {
    UserInvocable,
    ModelSelectable,
    AgentPreload,
}

/** Referência ou exemplo puramente textual, escolhido sob demanda dentro de orçamento. */
data class SkillReference(
    val id: String,
    val title: String,
    val content: String,
    val keywords: List<String> = emptyList(),
)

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
    /** C3.1: condições explícitas em que a skill deve ser ativada. */
    val whenToUse: List<String> = emptyList(),
    /** C3.1: contraexemplos e situações em que a skill não deve ser ativada. */
    val whenNotToUse: List<String> = emptyList(),
    /** C3.1: entradas necessárias para aplicar a skill. */
    val inputs: List<String> = emptyList(),
    /** C3.1: entrega observável esperada da skill. */
    val outputs: List<String> = emptyList(),
    /** C3.1/C3.4: IDs de skills que conflitam ou exigem escolha explícita em Combinado. */
    val conflictsWith: List<String> = emptyList(),
    /** C3.2: presença no menu para invocação explícita pelo usuário. */
    val userInvocable: Boolean = true,
    /** C3.2: elegível para seleção automática pelo modelo. */
    val modelSelectable: Boolean = true,
    /** C3.2: elegível para pré-carga por agente. */
    val agentPreload: Boolean = false,
    /** C3.2: destinos suportados (vazio = qualquer destino). */
    val supportedTargets: Set<String> = emptySet(),
    /** C3.2: padrões glob de caminho aos quais a skill se aplica (vazio = escopo geral). */
    val pathPatterns: List<String> = emptyList(),
    /** C3.2: escopo opcional (ex.: "global", "project" ou subpasta/módulo). */
    val scope: String? = null,
    /** C3.5: exemplos/referências textuais opcionais sob demanda. Nunca busca links nem executa scripts. */
    val references: List<SkillReference> = emptyList(),
) {
    val digest: String get() = skillDigest(instructions)
    val ref: SkillRef get() = SkillRef(id, version, digest)
    val compatible: Boolean get() = blocks.isEmpty()

    /** Resumo curto visível separado das condições de uso, contraexemplos e contrato. */
    val visibleSummary: String
        get() = description.ifBlank { instructions.lineSequence().firstOrNull().orEmpty().trim() }

    /** C3.2: metadados de ferramentas nunca concedem permissões no PromptLens. */
    val grantsToolPermissions: Boolean get() = false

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

    fun supportsUsage(form: SkillUsageForm): Boolean = when (form) {
        SkillUsageForm.UserInvocable -> userInvocable
        SkillUsageForm.ModelSelectable -> modelSelectable
        SkillUsageForm.AgentPreload -> agentPreload
    }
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
            description = "Coleta decisões ausentes para fechar um pedido vago, uma pergunta por decisão.",
            whenToUse = listOf(
                "pedido vago ou incompleto",
                "faltam decisões de produto ou escopo",
                "entrevista inicial para levantar requisitos",
                "fechar lacunas antes de planejar",
            ),
            whenNotToUse = listOf(
                "decisões já foram respondidas",
                "pedido simples e direto",
                "corrigir bug com causa conhecida",
                "apenas reescrever ou encurtar texto",
                "tradução simples",
            ),
            inputs = listOf("pedido original", "decisões já registradas"),
            outputs = listOf("perguntas de decisão", "dimensões avaliadas"),
            conflictsWith = listOf(GRILL_ME),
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
            description = "Desafia premissas e testa riscos de um plano com contraexemplos concretos.",
            whenToUse = listOf(
                "desafiar premissas de um plano",
                "testar suposições e riscos ocultos",
                "pressionar uma proposta com alternativas relevantes",
                "grill me",
                "contraexemplo",
            ),
            whenNotToUse = listOf(
                "não repetir o que já foi decidido",
                "pedido simples sem plano",
                "explorar ideias do zero",
                "investigar stacktrace ou crash",
                "tradução ou ajuste de ortografia",
            ),
            inputs = listOf("plano ou proposta", "premissas assumidas"),
            outputs = listOf("premissas testadas", "riscos e contraexemplos"),
            conflictsWith = listOf(QUESTIONNAIRE),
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
            description = "Explora três alternativas viáveis e distintas antes de escolher um caminho.",
            whenToUse = listOf(
                "explorar opções ou alternativas",
                "comparar caminhos diferentes",
                "brainstorm de abordagens",
                "não sei qual solução escolher",
            ),
            whenNotToUse = listOf(
                "avaliar viabilidade de uma única ideia já definida",
                "executar plano já escolhido",
                "corrigir erro de digitação ou tradução",
                "revisar texto pronto sem abrir alternativas",
            ),
            inputs = listOf("objetivo", "restrições"),
            outputs = listOf("alternativas viáveis"),
            conflictsWith = listOf(ASSESS),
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
            description = "Avalia viabilidade de uma ideia separando fatos com fonte, suposições e lacunas.",
            whenToUse = listOf(
                "avaliar viabilidade de uma ideia",
                "vale a pena implementar",
                "separar fatos, suposições e lacunas",
                "validar demanda antes de planejar",
            ),
            whenNotToUse = listOf(
                "gerar várias alternativas abertas",
                "iniciar plano executável direto",
                "depurar falha técnica ou crash",
                "reescrever prompt ou traduzir texto",
            ),
            inputs = listOf("ideia ou hipótese", "fatos e fontes disponíveis"),
            outputs = listOf("parecer de viabilidade e evidências"),
            conflictsWith = listOf(BRAINSTORM, PLAN),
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
            description = "Investiga um bug separando evidências, hipóteses rivais e passos de coleta.",
            whenToUse = listOf(
                "investigar bug ou defeito",
                "causa incerta de falha, erro ou crash",
                "comportamento inesperado sem reprodução confirmada",
                "levantar hipóteses e observação discriminante",
            ),
            whenNotToUse = listOf(
                "planejar feature nova",
                "causa já comprovada e correção definida",
                "revisar texto ou prompt",
                "saudação ou pedido simples",
            ),
            inputs = listOf("sintoma observado", "passos ou logs disponíveis"),
            outputs = listOf("hipóteses e observação discriminante"),
            conflictsWith = listOf(PLAN),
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
            description = "Transforma escopo e decisões em um plano executável com entregas verificáveis.",
            whenToUse = listOf(
                "montar plano executável",
                "planejar entregas com dependências e aceite",
                "quebrar escopo decidido em tarefas",
                "roadmap ou plano técnico",
            ),
            whenNotToUse = listOf(
                "causa do bug ainda é desconhecida",
                "ideia ainda não avaliada",
                "reescrever prompt curto",
                "apenas revisar qualidade sem planejar",
            ),
            inputs = listOf("escopo suficiente", "decisões tomadas"),
            outputs = listOf("plano executável com dependências"),
            conflictsWith = listOf(INVESTIGATE_BUG, ASSESS),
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
            description = "Reescreve um prompt preservando intenção e restrições explícitas.",
            whenToUse = listOf(
                "reescrever ou melhorar prompt",
                "deixar prompt mais claro para outra IA",
                "revisar texto do prompt autorizado",
                "remover instruções repetidas",
            ),
            whenNotToUse = listOf(
                "apenas diagnosticar sem reescrever",
                "não editar o texto original",
                "investigar bug ou crash",
                "explorar ideias abertas",
            ),
            inputs = listOf("prompt original"),
            outputs = listOf("prompt final reescrito"),
            conflictsWith = listOf(QUALITY_REVIEW),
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
            description = "Localiza lacunas, ambiguidades e contradições com trechos literais sem reescrever.",
            whenToUse = listOf(
                "revisar qualidade do pedido",
                "encontrar lacunas, ambiguidades ou contradições",
                "diagnosticar sem reescrever",
                "auditar critérios antes de enviar",
            ),
            whenNotToUse = listOf(
                "reescrever ou editar o texto automaticamente",
                "criar plano de entregas",
                "investigar stacktrace",
                "tradução ou saudação simples",
            ),
            inputs = listOf("pedido original"),
            outputs = listOf("diagnóstico com trechos de origem"),
            conflictsWith = listOf(REVIEW),
        ),
    )

    private fun builtIn(
        id: String,
        name: String,
        group: SkillGroup,
        capability: SkillCapability,
        script: String,
        version: Int = 1,
        description: String = "",
        whenToUse: List<String> = emptyList(),
        whenNotToUse: List<String> = emptyList(),
        inputs: List<String> = emptyList(),
        outputs: List<String> = emptyList(),
        conflictsWith: List<String> = emptyList(),
    ) = Skill(
        id = id,
        version = version,
        name = name,
        description = description,
        group = group,
        origin = SkillOrigin.BuiltIn,
        capability = capability,
        instructions = script.trimIndent().trim(),
        whenToUse = whenToUse,
        whenNotToUse = whenNotToUse,
        inputs = inputs,
        outputs = outputs,
        conflictsWith = conflictsWith,
        userInvocable = true,
        modelSelectable = true,
        agentPreload = false,
        scope = "global",
    )
}
