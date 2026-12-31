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
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.editor.FailureReason
import io.github.playertwo1.promptlens.ui.components.LensBrokenIris
import io.github.playertwo1.promptlens.ui.components.LensIconButton
import io.github.playertwo1.promptlens.ui.components.LensPrimaryButton
import io.github.playertwo1.promptlens.ui.components.LensSecondaryButton
import io.github.playertwo1.promptlens.ui.theme.LensTheme

/** Ação de recuperação contextual exibida no cartão ou banner de erro de melhoria. */
enum class ImproveRecoveryAction {
    OpenAccounts,
    Retry,
    OpenContext,
    OpenModes,
    Dismiss,
}

/** Plano compartilhado de recuperação: sempre tem ação principal e pode incluir ação secundária. */
data class ImproveRecoveryPlan(
    val primary: ImproveRecoveryAction,
    val secondary: ImproveRecoveryAction? = null,
)

/** Mapeia todos os 18 motivos de [FailureReason] para uma ação principal e opcional secundária. */
fun improveRecoveryPlan(reason: FailureReason): ImproveRecoveryPlan = when (reason) {
    FailureReason.NoProvider,
    FailureReason.ReauthRequired,
    FailureReason.ChosenUnavailable,
    FailureReason.ModelRemoved,
    FailureReason.Forbidden,
    FailureReason.Refused,
    -> ImproveRecoveryPlan(primary = ImproveRecoveryAction.OpenAccounts)

    FailureReason.Offline,
    FailureReason.ServiceUnavailable,
    FailureReason.Unexpected,
    -> ImproveRecoveryPlan(primary = ImproveRecoveryAction.Retry)

    FailureReason.SourceUnconfirmed -> ImproveRecoveryPlan(
        primary = ImproveRecoveryAction.Retry,
        secondary = ImproveRecoveryAction.OpenContext,
    )

    FailureReason.UsageLimit -> ImproveRecoveryPlan(
        primary = ImproveRecoveryAction.Retry,
        secondary = ImproveRecoveryAction.OpenAccounts,
    )

    FailureReason.SourceBlocked,
    FailureReason.OriginsChanged,
    FailureReason.RequestTooLarge,
    -> ImproveRecoveryPlan(primary = ImproveRecoveryAction.OpenContext)

    FailureReason.SkillUnavailable,
    FailureReason.SwarmUnavailable,
    -> ImproveRecoveryPlan(primary = ImproveRecoveryAction.OpenModes)

    FailureReason.OutputLimit,
    FailureReason.RedactionFailed,
    -> ImproveRecoveryPlan(primary = ImproveRecoveryAction.Dismiss)
}

/** Ação principal de recuperação para cada [FailureReason] (nunca nula). */
fun improveRecoveryAction(reason: FailureReason): ImproveRecoveryAction = improveRecoveryPlan(reason).primary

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
    FailureReason.ModelRemoved,
    FailureReason.Forbidden,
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

@StringRes
private fun ImproveRecoveryAction.labelRes(): Int = when (this) {
    ImproveRecoveryAction.OpenAccounts -> R.string.action_open_accounts
    ImproveRecoveryAction.Retry -> R.string.action_try_again
    ImproveRecoveryAction.OpenContext -> R.string.action_open_context
    ImproveRecoveryAction.OpenModes -> R.string.action_open_modes
    ImproveRecoveryAction.Dismiss -> R.string.action_back_to_editor
}

private fun ImproveRecoveryAction.dispatch(
    onOpenAccounts: () -> Unit,
    onRetry: () -> Unit,
    onOpenContext: () -> Unit,
    onOpenModes: () -> Unit,
    onDismiss: () -> Unit,
) {
    when (this) {
        ImproveRecoveryAction.OpenAccounts -> onOpenAccounts()
        ImproveRecoveryAction.Retry -> onRetry()
        ImproveRecoveryAction.OpenContext -> onOpenContext()
        ImproveRecoveryAction.OpenModes -> onOpenModes()
        ImproveRecoveryAction.Dismiss -> onDismiss()
    }
}

/**
 * Cartão compacto e dispensável de falha no Início: mantém o editor visível logo abaixo sem ocupar
 * a tela inteira, com íris quebrada de 52 dp, botão de dispensar e ações de recuperação diretas.
 */
@Composable
internal fun ImproveFailure(
    reason: FailureReason,
    onOpenAccounts: () -> Unit,
    onRetry: () -> Unit,
    onOpenContext: () -> Unit = {},
    onOpenModes: () -> Unit = {},
    onDismiss: () -> Unit = {},
    modifier: Modifier = Modifier,
) {
    val colors = LensTheme.colors
    val plan = improveRecoveryPlan(reason)
    val shape = RoundedCornerShape(22.dp)
    Column(
        modifier = modifier
            .fillMaxWidth()
            .clip(shape)
            .background(colors.surface)
            .border(1.dp, colors.divider, shape)
            .padding(14.dp)
            .testTag("improve_failure_card"),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalAlignment = Alignment.Top,
        ) {
            LensBrokenIris(size = 52.dp)
            Column(
                modifier = Modifier
                    .weight(1f)
                    .semantics(mergeDescendants = true) { liveRegion = LiveRegionMode.Polite },
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Text(text = stringResource(improveFailureTitle(reason)), style = LensTheme.type.title, color = colors.text)
                Text(text = stringResource(improveFailureDetail(reason)), style = LensTheme.type.body, color = colors.textSecondary)
            }
            LensIconButton(
                painter = painterResource(R.drawable.ic_close),
                contentDescription = stringResource(R.string.action_dismiss_error),
                onClick = onDismiss,
                tint = colors.textSecondary,
                modifier = Modifier.testTag("improve_failure_dismiss"),
            )
        }
        LensPrimaryButton(
            text = stringResource(plan.primary.labelRes()),
            onClick = { plan.primary.dispatch(onOpenAccounts, onRetry, onOpenContext, onOpenModes, onDismiss) },
        )
        plan.secondary?.let { secondary ->
            LensSecondaryButton(
                text = stringResource(secondary.labelRes()),
                onClick = { secondary.dispatch(onOpenAccounts, onRetry, onOpenContext, onOpenModes, onDismiss) },
            )
        }
    }
}

/** Falha no painel do balão: mesma íris quebrada de 52 dp, botão de dispensar e plano completo de recuperação. */
@Composable
fun ImproveErrorBanner(
    reason: FailureReason,
    onOpenAccounts: () -> Unit,
    onRetry: () -> Unit,
    onOpenContext: () -> Unit = {},
    onOpenModes: () -> Unit = {},
    onDismiss: () -> Unit = {},
    modifier: Modifier = Modifier,
) {
    val colors = LensTheme.colors
    val plan = improveRecoveryPlan(reason)
    val shape = RoundedCornerShape(22.dp)
    Column(
        modifier = modifier
            .fillMaxWidth()
            .clip(shape)
            .background(colors.surface)
            .border(1.dp, colors.divider, shape)
            .padding(14.dp)
            .testTag("improve_error_banner"),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalAlignment = Alignment.Top,
        ) {
            LensBrokenIris(size = 52.dp)
            Text(
                text = stringResource(improveFailureMessage(reason)),
                style = LensTheme.type.body,
                color = colors.text,
                modifier = Modifier
                    .weight(1f)
                    .semantics { liveRegion = LiveRegionMode.Polite },
            )
            LensIconButton(
                painter = painterResource(R.drawable.ic_close),
                contentDescription = stringResource(R.string.action_dismiss_error),
                onClick = onDismiss,
                tint = colors.textSecondary,
                modifier = Modifier.testTag("improve_banner_dismiss"),
            )
        }
        LensSecondaryButton(
            text = stringResource(plan.primary.labelRes()),
            onClick = { plan.primary.dispatch(onOpenAccounts, onRetry, onOpenContext, onOpenModes, onDismiss) },
        )
        plan.secondary?.let { secondary ->
            LensSecondaryButton(
                text = stringResource(secondary.labelRes()),
                onClick = { secondary.dispatch(onOpenAccounts, onRetry, onOpenContext, onOpenModes, onDismiss) },
            )
        }
    }
}
