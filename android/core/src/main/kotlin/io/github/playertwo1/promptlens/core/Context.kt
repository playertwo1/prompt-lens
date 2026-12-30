package io.github.playertwo1.promptlens.core

import java.math.BigDecimal
import java.math.RoundingMode
import java.util.Locale
import java.util.regex.Pattern

/**
 * Níveis de contexto (`context::Level` do Rust). Ordem de riqueza: Off < Basic < Standard < Deep < Max.
 * [uiLevel] é o número da UI (1..5), na mesma ordem.
 */
enum class ContextLevel(
    val uiLevel: Int,
    /** Orçamento de tokens BPE do bloco inteiro. */
    val budget: Int,
    /** Arquivos relevantes por palavra-chave. */
    val relevantFiles: Int,
    val snippetChars: Int,
    val diffChars: Int,
) {
    Off(1, 0, 0, 1400, 5000),
    Basic(2, 250, 0, 1400, 5000),
    Standard(3, 3_000, 0, 1400, 5000),
    Deep(4, 7_000, 6, 1400, 5000),
    Max(5, 11_250, 10, 1800, 9000),
    ;

    /** Posição de riqueza (`Level::rank` no Rust: 0 = Off). */
    val rank: Int get() = ordinal

    /** Nome estável (`Level::as_str`). */
    val wireName: String get() = name.lowercase(Locale.ROOT)

    fun atLeast(min: ContextLevel): Boolean = this >= min

    companion object {
        /** Gatilhos de gating (`context/mod.rs`): arquivos do projeto a partir de Standard. */
        val PROJECT_FILES: ContextLevel = Standard

        /** Git e relevância por palavra-chave a partir de Deep. */
        val GIT_CHANGES: ContextLevel = Deep
    }
}

/** Capacidade do ecossistema (skill, comando ou agente) que pode virar gatilho `/x`, `$x` ou `@x`. */
data class Capability(
    val kind: String,
    val name: String,
    val trigger: String,
    val description: String,
    val path: String,
    val priority: Int,
    val personal: Boolean,
)

/** Item de contexto. `chars` = caracteres do conteúdo; `tokens` = tokens BPE. */
data class Item(
    val id: String,
    val kind: String,
    val label: String,
    val note: String?,
    val content: String,
    val chars: Int,
    val tokens: Int = countTokensDefault(content),
    /** Quantos segredos foram mascarados dentro deste item. */
    val secretsMasked: Int = 0,
    /** Metadados nomeados dos segredos mascarados (sem valores brutos). */
    val maskedSecrets: List<RedactionEntry> = emptyList(),
) {
    fun withNote(note: String): Item = copy(note = note)
}

/** Constrói um item medindo caracteres e tokens BPE (`Item::new` do Rust). */
fun itemOf(
    id: String,
    kind: String,
    label: String,
    content: String,
    encoding: TokenEncoding = TokenEncoding.DEFAULT,
): Item = Item(
    id = id,
    kind = kind,
    label = label,
    note = null,
    content = content,
    chars = content.charCount(),
    tokens = countTokens(content, encoding),
)

/** Bloco de contexto montado para um pedido: itens e capacidades (sem coleta de arquivos). */
data class ContextBlock(
    val items: List<Item> = emptyList(),
    val capabilities: List<Capability> = emptyList(),
)

/** Anexo de imagem usado na mensagem do usuário. */
data class AttachedImage(val path: String, val name: String, val bytes: Long)

/** Prioridade por `kind`; quanto menor, mais cedo entra no orçamento. */
fun priority(kind: String): Int = when (kind) {
    "workspace", "agent" -> 0
    "skill", "rules" -> 1
    "spec", "stack" -> 2
    "skills", "file" -> 3
    "git" -> 4
    "tree" -> 5
    else -> 6
}

private const val TRIMMED = "…(trimmed to fit)"
private const val TRIM_MARKER_WITH_NEWLINE = "\n$TRIMMED"

/** Espaço mínimo restante (em tokens) para valer a pena cortar um item em vez de omiti-lo. */
const val MIN_TRIM_ROOM_TOKENS = 100

/** Motivo pelo qual um item foi omitido do orçamento de contexto. */
enum class OmissionReason {
    BudgetExhausted,
    InsufficientRemainingRoom,
}

/** Item omitido ao aplicar o orçamento de tokens. */
data class OmittedItem(
    val id: String,
    val kind: String,
    val label: String,
    val chars: Int,
    val tokens: Int,
    val reason: OmissionReason,
)

/** Resultado de [fitBudgetWithReport]. */
data class FitBudgetResult(
    val kept: List<Item>,
    val omitted: List<OmittedItem>,
)

/** Ordena (estável) por prioridade e aplica o orçamento de tokens BPE, retornando mantidos e omitidos. */
fun fitBudgetWithReport(
    items: List<Item>,
    budgetTokens: Int,
    encoding: TokenEncoding = TokenEncoding.DEFAULT,
): FitBudgetResult {
    val sorted = items.sortedBy { priority(it.kind) }
    val out = mutableListOf<Item>()
    val omitted = mutableListOf<OmittedItem>()
    var used = 0
    val markerTokens = countTokens(TRIM_MARKER_WITH_NEWLINE, encoding)

    for (item in sorted) {
        val chars = item.content.charCount()
        val tokens = countTokens(item.content, encoding)
        if (used >= budgetTokens) {
            omitted += OmittedItem(item.id, item.kind, item.label, chars, tokens, OmissionReason.BudgetExhausted)
            continue
        }
        val remaining = budgetTokens - used
        if (tokens <= remaining) {
            used += tokens
            out += item.copy(chars = chars, tokens = tokens)
        } else if (remaining > MIN_TRIM_ROOM_TOKENS) {
            val headRoom = (remaining - markerTokens).coerceAtLeast(0)
            var head = truncateToTokens(item.content, headRoom, encoding)
            var content = "$head$TRIM_MARKER_WITH_NEWLINE"
            var finalTokens = countTokens(content, encoding)
            var target = headRoom
            while (finalTokens > remaining && target > 0) {
                target--
                head = truncateToTokens(item.content, target, encoding)
                content = "$head$TRIM_MARKER_WITH_NEWLINE"
                finalTokens = countTokens(content, encoding)
            }
            out += item.copy(
                chars = content.charCount(),
                tokens = finalTokens,
                content = content,
                note = "trimmed",
            )
            used = budgetTokens
        } else {
            omitted += OmittedItem(
                item.id,
                item.kind,
                item.label,
                chars,
                tokens,
                OmissionReason.InsufficientRemainingRoom,
            )
        }
    }
    return FitBudgetResult(out, omitted)
}

/** Ordena (estável) por prioridade e aplica o orçamento de tokens BPE. */
fun fitBudget(
    items: List<Item>,
    budgetTokens: Int,
    encoding: TokenEncoding = TokenEncoding.DEFAULT,
): List<Item> = fitBudgetWithReport(items, budgetTokens, encoding).kept

/** Escapa um valor de atributo XML. */
fun escapeAttr(s: String): String = s.replace("&", "&amp;").replace("\"", "&quot;").replace("<", "&lt;").replace(">", "&gt;")

// Tags estruturais (case-insensitive) que o conteúdo não pode forjar (anti prompt injection).
private val STRUCT_TAG: Pattern = Rx.compile(
    "<(/?(?:item|project_context|request|previous_prompt|refinement_instruction)${Rx.B})",
    true,
)

/** Neutraliza tags estruturais dentro do conteúdo, preservando código comum como `<T>`. */
fun asMaterial(content: String): String = STRUCT_TAG.matcher(content).let { m ->
    val sb = StringBuilder(content.length + 16)
    var last = 0
    while (m.find()) {
        sb.append(content, last, m.start()).append("&lt;").append(m.group(1))
        last = m.end()
    }
    sb.append(content, last, content.length).toString()
}

/** `<project_context>…</project_context>`; vazio se não há itens. */
fun formatProjectContext(items: List<Item>): String {
    if (items.isEmpty()) return ""
    val blocks = items.map { i ->
        val note = i.note?.takeIf { it.isNotEmpty() }?.let { " note=\"${escapeAttr(it)}\"" } ?: ""
        "<item kind=\"${escapeAttr(i.kind)}\" label=\"${escapeAttr(i.label)}\"$note>\n" +
            "${asMaterial(i.content)}\n</item>"
    }
    return "<project_context>\n${blocks.joinToString("\n\n")}\n</project_context>"
}

/** `{:.1} MB` do Rust, com arredondamento half-even sobre o valor binário exato. */
private fun megabytes(bytes: Long): String {
    val mb = BigDecimal(bytes.toDouble() / (1024.0 * 1024.0)).setScale(1, RoundingMode.HALF_EVEN)
    return "$mb MB"
}

/** Mensagem final do usuário, sem refinamento. */
fun buildUserMessage(
    context: List<Item>,
    prompt: String,
    images: List<AttachedImage> = emptyList(),
    otherFiles: List<String> = emptyList(),
): String = buildUserMessageWithRefinement(context, prompt, images, otherFiles, null, null, false)

/**
 * Mensagem final do usuário: contexto (se houver), `<request>`, instrução e blocos opcionais de
 * imagens e arquivos, separados por linha em branco. Suporta refinamento iterativo
 * (`<previous_prompt>` + `<refinement_instruction>`) e continuação de rascunho truncado.
 */
@Suppress("LongParameterList")
fun buildUserMessageWithRefinement(
    context: List<Item>,
    prompt: String,
    images: List<AttachedImage>,
    otherFiles: List<String>,
    priorResult: String?,
    refinement: String?,
    continuation: Boolean,
    target: OptimizationTarget = OptimizationTarget.USER_PROMPT,
): String {
    val sections = mutableListOf<String>()
    val ctx = formatProjectContext(context)
    if (ctx.isNotEmpty()) sections += ctx
    sections += "<request>\n${prompt.rustTrim()}\n</request>"
    val prior = priorResult?.rustTrim()?.takeIf { it.isNotEmpty() }
    val refine = refinement?.rustTrim()?.takeIf { it.isNotEmpty() }
    val rewriteInstruction = when (target) {
        OptimizationTarget.USER_PROMPT -> "Rewrite the request above into the final prompt."
        OptimizationTarget.SYSTEM_PROMPT -> "Rewrite the request above into the final reusable system prompt."
    }
    val refineInstruction = when (target) {
        OptimizationTarget.USER_PROMPT ->
            "Revise the previous prompt above according to the refinement instruction, while staying faithful to the original request and project context."
        OptimizationTarget.SYSTEM_PROMPT ->
            "Revise the previous system prompt above according to the refinement instruction, while staying faithful to the original intent and project context."
    }
    val continueInstruction = when (target) {
        OptimizationTarget.USER_PROMPT ->
            "The previous prompt above was cut off at the token limit. Continue immediately from where it stopped and output only the missing remainder to finish the prompt. Do not repeat any text already present in <previous_prompt>, and do not add any preamble or explanation."
        OptimizationTarget.SYSTEM_PROMPT ->
            "The previous system prompt above was cut off at the token limit. Continue immediately from where it stopped and output only the missing remainder to finish the system prompt. Do not repeat any text already present in <previous_prompt>, and do not add any preamble or explanation."
    }
    if (continuation) {
        if (prior != null) {
            sections += "<previous_prompt>\n${asMaterial(prior)}\n</previous_prompt>"
            sections += continueInstruction
        } else {
            sections += rewriteInstruction
        }
    } else if (prior != null && refine != null) {
        sections += "<previous_prompt>\n${asMaterial(prior)}\n</previous_prompt>"
        sections += "<refinement_instruction>\n${asMaterial(refine)}\n</refinement_instruction>"
        sections += refineInstruction
    } else {
        sections += rewriteInstruction
    }
    if (images.isNotEmpty()) {
        val lines = images.mapIndexed { i, im -> "${i + 1}. ${im.path} (${im.name}, ${megabytes(im.bytes)})" }
        sections += "<attached_images>\n${lines.joinToString("\n")}\n</attached_images>"
    }
    if (otherFiles.isNotEmpty()) {
        val lines = otherFiles.mapIndexed { i, p -> "${i + 1}. $p" }
        sections += "<attached_files>\n${lines.joinToString("\n")}\n</attached_files>"
    }
    return sections.joinToString("\n\n")
}
