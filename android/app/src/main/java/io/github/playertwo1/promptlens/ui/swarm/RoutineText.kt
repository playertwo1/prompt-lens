package io.github.playertwo1.promptlens.ui.swarm

import androidx.compose.runtime.Composable
import androidx.compose.ui.res.stringResource
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.agent.history.SessionCodec
import io.github.playertwo1.promptlens.swarm.SwarmRun
import io.github.playertwo1.promptlens.swarm.Verdict
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonPrimitive

/** Ordem de leitura dos campos conhecidos; os demais vêm depois, em ordem alfabética, como no Windows. */
private val ROUTINE_FIELDS = linkedMapOf(
    "escopo" to R.string.swarm_routine_field_scope,
    "criterios" to R.string.swarm_routine_field_criteria,
    "plano" to R.string.swarm_routine_field_plan,
    "etapas" to R.string.swarm_routine_field_steps,
    "parecer" to R.string.swarm_routine_field_verdict,
    "pendencias" to R.string.swarm_routine_field_pending,
)

private val ROUTINE_VERDICTS = mapOf(
    "approve" to Verdict.Approve,
    "reject" to Verdict.Reject,
    "tie" to Verdict.Tie,
    "needs_input" to Verdict.NeedsInput,
)

/** A entrega como a pessoa lê: a etapa de rotina devolve campos em JSON; o resto já é texto. */
@Composable
internal fun readableOutput(run: SwarmRun, content: String): String {
    if (run.plan.routine == null) return content
    val labels = ROUTINE_FIELDS.mapValues { stringResource(it.value) }
    val verdicts = ROUTINE_VERDICTS.mapValues { stringResource(it.value.label) }
    return routineMarkdown(content, labels, verdicts, stringResource(R.string.swarm_routine_field_none))
}

/** Campos tipados em Markdown. Conteúdo fora do contrato volta como veio, para nada sumir da tela. */
internal fun routineMarkdown(
    content: String,
    labels: Map<String, String>,
    verdicts: Map<String, String>,
    none: String,
): String {
    val fields = SessionCodec.parse(content)?.takeIf { it.isNotEmpty() } ?: return content
    val order = labels.keys.filter { it in fields } + (fields.keys - labels.keys).sorted()
    return order.map { key ->
        val body = when (val value = fields.getValue(key)) {
            is JsonArray -> value.map { "- " + (it.text() ?: return content) }.joinToString("\n").ifEmpty { none }
            else -> value.text()?.let { verdicts[it] ?: it } ?: return content
        }
        "**${labels[key] ?: key}**\n\n$body"
    }.joinToString("\n\n")
}

private fun JsonElement.text(): String? = (this as? JsonPrimitive)?.takeIf { it.isString }?.content
