package io.github.playertwo1.promptlens.ui.editor

import androidx.annotation.StringRes
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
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

/** Ação de recuperação contextual exibida nos cartões e banners de erro de melhoria. */
enum class ImproveRecoveryAction {
    OpenAccounts,
    Retry,
    OpenContext,
    OpenModes,
    Dismiss,
}

/** Plano compartilhado de recuperação: uma ação principal e, quando útil, uma alternativa direta. */
data class ImproveRecoveryPlan(
    val primary: ImproveRecoveryAction,
    val secondary: ImproveRecoveryAction? = null,
)

/** Mapeia cada [FailureReason] para seu plano de recuperação no Início e no balão flutuante. */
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

/** Mapeia cada [FailureReason] para sua ação principal de recuperação. */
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
private fun recoveryActionLabel(action: ImproveRecoveryAction): Int = when (action) {
    ImproveRecoveryAction.OpenAccounts -> R.string.action_open_accounts
    ImproveRecoveryAction.Retry -> R.string.action_try_again
    ImproveRecoveryAction.OpenContext -> R.string.action_open_context
    ImproveRecoveryAction.OpenModes -> R.string.action_open_modes
    ImproveRecoveryAction.Dismiss -> R.string.action_dismiss_failure
}

private fun recoveryActionClick(
    action: ImproveRecoveryAction,
    onOpenAccounts: () -> Unit,
    onRetry: () -> Unit,
    onOpenContext: () -> Unit,
    onOpenModes: () -> Unit,
    onDismiss: () -> Unit,
): () -> Unit = when (action) {
    ImproveRecoveryAction.OpenAccounts -> onOpenAccounts
    ImproveRecoveryAction.Retry -> onRetry
    ImproveRecoveryAction.OpenContext -> onOpenContext
    ImproveRecoveryAction.OpenModes -> onOpenModes
    ImproveRecoveryAction.Dismiss -> onDismiss
}

/**
 * Cartão compacto e dispensável de falha no Início: a íris quebrada de 52 dp, título, explicação,
 * botão de fechar e ações diretas sem esconder o editor do rascunho logo abaixo.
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
    val cardShape = RoundedCornerShape(22.dp)
    val irisBadgeShape = LensTheme.shapes.control
    val plan = improveRecoveryPlan(reason)
    Column(
        modifier = modifier
            .fillMaxWidth()
            .clip(cardShape)
            .background(colors.surface)
            .border(1.dp, colors.divider, cardShape)
            .padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Box(
                modifier = Modifier
                    .size(52.dp)
                    .clip(irisBadgeShape)
                    .background(colors.background)
                    .border(1.dp, colors.divider, irisBadgeShape),
                contentAlignment = Alignment.Center,
            ) {
                LensBrokenIris(size = 52.dp)
            }
            Text(
                text = stringResource(improveFailureTitle(reason)),
                style = LensTheme.type.appName,
                color = colors.text,
                modifier = Modifier
                    .weight(1f)
                    .semantics { liveRegion = LiveRegionMode.Polite },
            )
            LensIconButton(
                painter = painterResource(R.drawable.ic_close),
                contentDescription = stringResource(R.string.action_dismiss_failure_cd),
                onClick = onDismiss,
                tint = colors.textSecondary,
            )
        }
        Text(
            text = stringResource(improveFailureDetail(reason)),
            style = LensTheme.type.body,
            color = colors.textSecondary,
            modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
        )
        FlowRow(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            LensPrimaryButton(
                text = stringResource(recoveryActionLabel(plan.primary)),
                onClick = recoveryActionClick(
                    action = plan.primary,
                    onOpenAccounts = onOpenAccounts,
                    onRetry = onRetry,
                    onOpenContext = onOpenContext,
                    onOpenModes = onOpenModes,
                    onDismiss = onDismiss,
                ),
                fillMaxWidth = false,
            )
            plan.secondary?.let { secondary ->
                LensSecondaryButton(
                    text = stringResource(recoveryActionLabel(secondary)),
                    onClick = recoveryActionClick(
                        action = secondary,
                        onOpenAccounts = onOpenAccounts,
                        onRetry = onRetry,
                        onOpenContext = onOpenContext,
                        onOpenModes = onOpenModes,
                        onDismiss = onDismiss,
                    ),
                    fillMaxWidth = false,
                )
            }
        }
    }
}

/** Falha no painel do balão: a mesma íris quebrada de 52 dp, motivo, botão de fechar e ações de recuperação. */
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
    Column(
        modifier = modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(22.dp))
            .background(colors.surface)
            .border(1.dp, colors.divider, RoundedCornerShape(22.dp))
            .padding(14.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.Top,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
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
                contentDescription = stringResource(R.string.action_dismiss_failure_cd),
                onClick = onDismiss,
                tint = colors.textSecondary,
            )
        }
        FlowRow(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            LensSecondaryButton(
                text = stringResource(recoveryActionLabel(plan.primary)),
                onClick = recoveryActionClick(
                    action = plan.primary,
                    onOpenAccounts = onOpenAccounts,
                    onRetry = onRetry,
                    onOpenContext = onOpenContext,
                    onOpenModes = onOpenModes,
                    onDismiss = onDismiss,
                ),
                fillMaxWidth = false,
            )
            plan.secondary?.let { secondary ->
                LensSecondaryButton(
                    text = stringResource(recoveryActionLabel(secondary)),
                    onClick = recoveryActionClick(
                        action = secondary,
                        onOpenAccounts = onOpenAccounts,
                        onRetry = onRetry,
                        onOpenContext = onOpenContext,
                        onOpenModes = onOpenModes,
                        onDismiss = onDismiss,
                    ),
                    fillMaxWidth = false,
                )
            }
        }
    }
}
