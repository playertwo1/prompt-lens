package io.github.playertwo1.promptlens.ui.editor

import androidx.annotation.StringRes
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.editor.FailureReason
import io.github.playertwo1.promptlens.ui.components.LensNote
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

/**
 * Banner de erro de melhoria com borda semântica de erro e ação contextual de recuperação.
 * Reutilizado no Início e no Balão flutuante, preservando o rascunho em edição.
 */
@Composable
fun ImproveErrorBanner(
    reason: FailureReason,
    onOpenAccounts: () -> Unit,
    onRetry: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val recovery = improveRecoveryAction(reason)
    LensNote(
        text = stringResource(improveFailureMessage(reason)),
        modifier = modifier,
        borderColor = LensTheme.colors.error,
        action = recovery?.let { action ->
            {
                when (action) {
                    ImproveRecoveryAction.OpenAccounts -> LensSecondaryButton(
                        text = stringResource(R.string.action_open_accounts),
                        onClick = onOpenAccounts,
                    )
                    ImproveRecoveryAction.Retry -> LensSecondaryButton(
                        text = stringResource(R.string.action_try_again),
                        onClick = onRetry,
                    )
                }
            }
        },
    )
}
