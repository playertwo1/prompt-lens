package io.github.playertwo1.promptlens.ui.editor

import androidx.annotation.StringRes
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.editor.FailureReason
import io.github.playertwo1.promptlens.ui.components.LensBrokenIris
import io.github.playertwo1.promptlens.ui.components.LensPrimaryButton
import io.github.playertwo1.promptlens.ui.components.LensSecondaryButton
import io.github.playertwo1.promptlens.ui.theme.LensTheme

/** Ação de recuperação contextual exibida no banner de erro de melhoria. */
enum class ImproveRecoveryAction {
    OpenAccounts,
    Retry,
}

/** Mapeia cada [FailureReason] para sua ação de recuperação (ou null quando não há botão inline). */
fun improveRecoveryAction(reason: FailureReason): ImproveRecoveryAction? = when (reason) {
    FailureReason.NoProvider,
    FailureReason.ReauthRequired,
    FailureReason.ChosenUnavailable,
    FailureReason.ModelRemoved,
    FailureReason.Forbidden,
    -> ImproveRecoveryAction.OpenAccounts

    FailureReason.Offline,
    FailureReason.ServiceUnavailable,
    FailureReason.UsageLimit,
    FailureReason.Unexpected,
    -> ImproveRecoveryAction.Retry

    // Repetir igual daria o mesmo resultado: a pessoa precisa rever o pedido, as fontes ou as instruções.
    FailureReason.RedactionFailed,
    FailureReason.Refused,
    FailureReason.OutputLimit,
    FailureReason.RequestTooLarge,
    FailureReason.SourceBlocked,
    FailureReason.SourceUnconfirmed,
    FailureReason.OriginsChanged,
    FailureReason.SkillUnavailable,
    FailureReason.SwarmUnavailable,
    -> null
}

/** Mensagem localizada para cada motivo de falha de melhoria. */
@StringRes
fun improveFailureMessage(reason: FailureReason): Int = when (reason) {
    FailureReason.NoProvider -> R.string.failure_no_provider
    FailureReason.Unexpected -> R.string.failure_unexpected
    FailureReason.RedactionFailed -> R.string.failure_redaction
    FailureReason.ReauthRequired -> R.string.failure_reauth
    FailureReason.UsageLimit -> R.string.failure_usage_limit
    FailureReason.Offline -> R.string.failure_offline
    FailureReason.Forbidden -> R.string.failure_forbidden
    FailureReason.ServiceUnavailable -> R.string.failure_service
    FailureReason.ModelRemoved -> R.string.contas_model_removed
    FailureReason.ChosenUnavailable -> R.string.failure_chosen_unavailable
    FailureReason.Refused -> R.string.failure_refused
    FailureReason.OutputLimit -> R.string.failure_output_limit
    FailureReason.RequestTooLarge -> R.string.failure_request_too_large
    FailureReason.SourceBlocked -> R.string.source_send_blocked
    FailureReason.SourceUnconfirmed -> R.string.source_send_unconfirmed
    FailureReason.OriginsChanged -> R.string.origins_changed_review
    FailureReason.SkillUnavailable -> R.string.skill_unavailable
    FailureReason.SwarmUnavailable -> R.string.swarm_unavailable
}

/** Título curto da falha no Início. Só diz que o envio foi interrompido quando nada chegou a sair. */
@StringRes
internal fun improveFailureTitle(reason: FailureReason): Int = when (reason) {
    FailureReason.Offline -> R.string.failure_title_offline
    FailureReason.UsageLimit -> R.string.failure_title_limit
    FailureReason.NoProvider -> R.string.failure_title_no_account
    FailureReason.ReauthRequired,
    FailureReason.ChosenUnavailable,
    -> R.string.failure_title_account
    FailureReason.RedactionFailed,
    FailureReason.SourceBlocked,
    FailureReason.SourceUnconfirmed,
    FailureReason.OriginsChanged,
    -> R.string.failure_title_not_sent
    else -> R.string.failure_title_generic
}

/** Explicação abaixo do título: a mensagem completa, sem repetir o que o título já diz. */
@StringRes
internal fun improveFailureDetail(reason: FailureReason): Int = when (reason) {
    FailureReason.Offline -> R.string.failure_detail_offline
    FailureReason.UsageLimit -> R.string.failure_detail_limit
    else -> improveFailureMessage(reason)
}

/**
 * Falha no Início: a íris perde duas lâminas, e abaixo ficam o motivo e a saída. O rascunho continua editável
 * logo depois.
 */
@Composable
internal fun ImproveFailure(reason: FailureReason, onOpenAccounts: () -> Unit, onRetry: () -> Unit, modifier: Modifier = Modifier) {
    val colors = LensTheme.colors
    Column(modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(14.dp)) {
        LensBrokenIris(size = 176.dp, modifier = Modifier.align(Alignment.CenterHorizontally))
        Column(
            modifier = Modifier.semantics(mergeDescendants = true) { liveRegion = LiveRegionMode.Polite },
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            Text(text = stringResource(improveFailureTitle(reason)), style = LensTheme.type.title, color = colors.text)
            Text(text = stringResource(improveFailureDetail(reason)), style = LensTheme.type.body, color = colors.textSecondary)
        }
        when (improveRecoveryAction(reason)) {
            ImproveRecoveryAction.OpenAccounts -> LensPrimaryButton(stringResource(R.string.action_open_accounts), onOpenAccounts)
            ImproveRecoveryAction.Retry -> LensPrimaryButton(stringResource(R.string.action_try_again), onRetry)
            null -> Unit
        }
        // Com o limite atingido, trocar de conta ou de modelo também resolve.
        if (reason == FailureReason.UsageLimit) {
            LensSecondaryButton(text = stringResource(R.string.action_open_accounts), onClick = onOpenAccounts)
        }
    }
}

/** Falha no painel do balão: a mesma íris quebrada em tamanho pequeno, com o motivo e a ação ao lado. */
@Composable
fun ImproveErrorBanner(
    reason: FailureReason,
    onOpenAccounts: () -> Unit,
    onRetry: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = LensTheme.colors
    Row(
        modifier = modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(22.dp))
            .background(colors.surface)
            .border(1.dp, colors.divider, RoundedCornerShape(22.dp))
            .padding(14.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        LensBrokenIris(size = 52.dp)
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Text(
                text = stringResource(improveFailureMessage(reason)),
                style = LensTheme.type.body,
                color = colors.text,
                modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
            )
            when (improveRecoveryAction(reason)) {
                ImproveRecoveryAction.OpenAccounts -> LensSecondaryButton(stringResource(R.string.action_open_accounts), onOpenAccounts)
                ImproveRecoveryAction.Retry -> LensSecondaryButton(stringResource(R.string.action_try_again), onRetry)
                null -> Unit
            }
        }
    }
}
