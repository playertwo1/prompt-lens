package io.github.playertwo1.promptlens.core

/** Tudo o que define uma chamada de "melhorar". */
data class EnhanceParams(
    val prompt: String,
    val target: OptimizationTarget = OptimizationTarget.USER_PROMPT,
    val style: Style = Style.BALANCED,
    val structure: Structure? = null,
    val agent: String? = null,
    /** `auto` ou código de idioma. */
    val outputLanguage: String = "auto",
    val customInstructions: String = "",
    /** Textos das regras que já valem para este projeto (`applicableRules`). */
    val rules: List<String> = emptyList(),
    val context: ContextBlock = ContextBlock(),
    val images: List<AttachedImage> = emptyList(),
    val otherFiles: List<String> = emptyList(),
    /** A lista de comandos/skills foi lida de fato (só então `/xyz` desconhecido vira texto comum). */
    val listRead: Boolean = context.capabilities.isNotEmpty(),
    /** Resultado melhorado anterior (refinamento ou continuação). */
    val priorResult: String? = null,
    /** Instrução de follow-up aplicada sobre [priorResult]. */
    val refinement: String? = null,
    /** `true` ao continuar um rascunho truncado: pede só o sufixo restante. */
    val continuation: Boolean = false,
)

/** Par `system`/`user` pronto para o modelo. */
data class EnhanceInput(
    val system: String,
    val user: String,
    /** Comando inicial (`/tdd`) que será devolvido na frente da resposta. */
    val activeCommand: String?,
    /** O que o modelo recebe em `<request>` (sem o comando). */
    val request: String,
    /** Preenchido quando o prompt é só um comando e não há anexos: devolve o texto como veio. */
    val bypass: String?,
    /** Prefixo parcial preservado durante uma continuação de resposta truncada. */
    val continuationPrefix: String?,
)

/** Pedido + contexto + regras viram o par `system`/`user`. */
fun buildEnhanceInput(p: EnhanceParams): EnhanceInput {
    val known = p.context.capabilities.map { it.trigger }
    val trimmed = p.prompt.rustTrim()
    val noFiles = p.images.isEmpty() && p.otherFiles.isEmpty()
    val hasPrior = p.priorResult?.rustTrim()?.isNotEmpty() == true
    val isContinuing = p.continuation && hasPrior
    val isRefining = !isContinuing && hasPrior && p.refinement?.rustTrim()?.isNotEmpty() == true
    if (noFiles && !isRefining && !isContinuing && isBareCommand(trimmed, known)) {
        return EnhanceInput(
            system = "",
            user = "",
            activeCommand = null,
            request = trimmed,
            bypass = trimmed,
            continuationPrefix = null,
        )
    }
    val lead = splitLeadCommand(trimmed, known, p.listRead)
    val activeCommand = lead?.command
    val request = lead?.rest ?: trimmed
    val system = buildSystemPrompt(
        SystemPromptInput(
            target = p.target,
            style = p.style,
            structure = p.structure,
            agent = p.agent,
            activeCommand = activeCommand,
            hasSkillsCatalog = p.context.items.any { it.kind == "skills" },
            language = p.outputLanguage,
            requestForLang = request,
            custom = p.customInstructions,
            rules = p.rules,
        ),
    )
    val user = buildUserMessageWithRefinement(
        p.context.items,
        request,
        p.images,
        p.otherFiles,
        p.priorResult,
        p.refinement,
        isContinuing,
        p.target,
    )
    return EnhanceInput(
        system = system,
        user = user,
        activeCommand = activeCommand,
        request = request,
        bypass = null,
        continuationPrefix = if (isContinuing) p.priorResult else null,
    )
}

/** Pós-processa a resposta do modelo: tira `<think>`, limpa preâmbulo/cercas e recoloca o comando. Null = vazia. */
fun finishOutput(raw: String, activeCommand: String?): String? {
    val cleaned = cleanOutput(stripThink(raw))
    return if (activeCommand != null) {
        restoreLeadCommand(activeCommand, cleaned)
    } else {
        cleaned.takeIf { it.isNotEmpty() }
    }
}

/**
 * Pós-processa uma continuação: limpa o sufixo, costura sobre [prefix] removendo a sobreposição
 * na fronteira e garante exatamente um comando inicial, sem duplicação. Null = vazia.
 */
fun finishContinuationOutput(prefix: String, rawSuffix: String, activeCommand: String?): String? {
    val cleaned = cleanContinuationSuffix(rawSuffix)
    if (cleaned.rustTrim().isEmpty()) return null
    val suffixForStitch = if (activeCommand != null &&
        hasLeadCommand(activeCommand, prefix) &&
        !cleaned.startsWith(prefix) &&
        !prefix.rustTrimEnd().endsWith(activeCommand)
    ) {
        stripLeadCommand(activeCommand, cleaned) ?: cleaned
    } else {
        cleaned
    }
    val stitched = stitchContinuation(prefix, suffixForStitch)
    val finalText = when {
        activeCommand != null && hasLeadCommand(activeCommand, stitched) -> stitched.rustTrim()
        activeCommand != null -> restoreLeadCommand(activeCommand, stitched)
        else -> stitched
    }
    return finalText.takeIf { it.rustTrim().isNotEmpty() }
}
