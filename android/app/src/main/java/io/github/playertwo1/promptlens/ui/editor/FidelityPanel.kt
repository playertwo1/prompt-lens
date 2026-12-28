package io.github.playertwo1.promptlens.ui.editor

import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.core.FidelityReport
import io.github.playertwo1.promptlens.editor.ImproveResult
import io.github.playertwo1.promptlens.ui.components.LensCaption
import io.github.playertwo1.promptlens.ui.components.LensCard
import io.github.playertwo1.promptlens.ui.components.LensListRow
import io.github.playertwo1.promptlens.ui.components.LensSecondaryButton
import io.github.playertwo1.promptlens.ui.theme.LensTheme

/** Achados a mostrar: permanece visível enquanto houver itens pendentes, inclusive durante edição manual. */
internal fun visibleFidelity(result: ImproveResult): FidelityReport? = result.fidelity?.takeIf { it.missing.isNotEmpty() || it.added.isNotEmpty() }

/** Combina o pedido de correção com o texto já digitado no campo de refinamento, sem apagar notas manuais. */
internal fun mergeCorrectionIntoRefinement(
    existing: String,
    correction: String,
    correctionIntro: String,
): String {
    val trimmed = existing.trim()
    return if (trimmed.isEmpty() || trimmed.contains(correctionIntro)) {
        correction
    } else {
        "$trimmed\n\n$correction"
    }
}

/** Pedido de correção para a pessoa revisar e enviar. */
internal fun correctionText(
    report: FidelityReport,
    intro: String,
    restore: String,
    removeOrJustify: String,
): String = buildString {
    append(intro)
    listOf(restore to report.missing, removeOrJustify to report.added).forEach { (heading, findings) ->
        if (findings.isNotEmpty()) {
            append("\n\n").append(heading)
            findings.forEach { append("\n- ").append(it.text) }
        }
    }
}

/**
 * Painel recolhível perto do resultado. "Preparar correção" preenche e foca o campo inline de
 * refinamento para a pessoa revisar antes de enviar. Nada é enviado automaticamente.
 */
@Composable
internal fun FidelityPanel(
    result: ImproveResult,
    onPrepareCorrection: (String) -> Unit,
    enabled: Boolean = true,
) {
    val report = visibleFidelity(result) ?: return
    var open by remember(result.draftId, result.revision, result.text) { mutableStateOf(false) }
    var prepared by remember(report) { mutableStateOf(false) }
    val missing = stringResource(R.string.fidelity_missing, report.missing.size)
    val added = stringResource(R.string.fidelity_added, report.added.size)
    val summary = listOfNotNull(
        missing.takeIf { report.missing.isNotEmpty() },
        added.takeIf { report.added.isNotEmpty() },
    ).joinToString(" · ")
    val correction = correctionText(
        report,
        stringResource(R.string.fidelity_correction_intro),
        stringResource(R.string.fidelity_correction_restore),
        stringResource(R.string.fidelity_correction_remove),
    )

    LensCard(modifier = Modifier.testTag("fidelity_panel")) {
        LensListRow(
            headline = summary,
            supporting = stringResource(R.string.fidelity_note),
            onClick = { open = !open },
            horizontalPadding = 0.dp,
            modifier = Modifier.testTag("fidelity_toggle"),
        )
        if (open) {
            listOf(missing to report.missing, added to report.added).forEach { (heading, findings) ->
                if (findings.isNotEmpty()) {
                    Text(
                        heading,
                        style = LensTheme.type.action,
                        color = LensTheme.colors.text,
                        modifier = Modifier.padding(top = 8.dp),
                    )
                    findings.forEach {
                        Text("• ${it.text}", style = LensTheme.type.body, color = LensTheme.colors.text)
                    }
                }
            }
            LensSecondaryButton(
                text = stringResource(R.string.fidelity_prepare),
                onClick = {
                    onPrepareCorrection(correction)
                    prepared = true
                },
                enabled = enabled,
                icon = R.drawable.ic_spark,
                modifier = Modifier.padding(top = 12.dp).testTag("fidelity_prepare"),
            )
            if (prepared) LensCaption(stringResource(R.string.fidelity_prepared), modifier = Modifier.padding(top = 8.dp))
        }
    }
}
