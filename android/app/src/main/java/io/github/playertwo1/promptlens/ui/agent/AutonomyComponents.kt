package io.github.playertwo1.promptlens.ui.agent

import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.disabled
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.agent.ChatSession
import io.github.playertwo1.promptlens.agent.autonomy.AutonomyMode
import io.github.playertwo1.promptlens.agent.autonomy.EffectState
import io.github.playertwo1.promptlens.agent.autonomy.EffectView
import io.github.playertwo1.promptlens.ui.components.LensCaption
import io.github.playertwo1.promptlens.ui.components.LensCard
import io.github.playertwo1.promptlens.ui.components.LensHoldButton
import io.github.playertwo1.promptlens.ui.components.LensListRow
import io.github.playertwo1.promptlens.ui.components.LensNote
import io.github.playertwo1.promptlens.ui.components.LensPrimaryButton
import io.github.playertwo1.promptlens.ui.components.LensSecondaryButton
import io.github.playertwo1.promptlens.ui.components.LensSectionTitle
import io.github.playertwo1.promptlens.ui.components.LensTile
import io.github.playertwo1.promptlens.ui.editor.LensRowDivider
import io.github.playertwo1.promptlens.ui.editor.LensScreenTitle
import io.github.playertwo1.promptlens.ui.theme.LensTheme

@StringRes
fun AutonomyMode.labelRes(): Int = when (this) {
    AutonomyMode.Supervised -> R.string.autonomy_mode_supervised
    AutonomyMode.Moderate -> R.string.autonomy_mode_moderate
    AutonomyMode.Advanced -> R.string.autonomy_mode_advanced
}

@StringRes
private fun AutonomyMode.descriptionRes(): Int = when (this) {
    AutonomyMode.Supervised -> R.string.autonomy_mode_supervised_desc
    AutonomyMode.Moderate -> R.string.autonomy_mode_moderate_desc
    AutonomyMode.Advanced -> R.string.autonomy_mode_advanced_desc
}

@DrawableRes
private fun AutonomyMode.iconRes(): Int = when (this) {
    AutonomyMode.Supervised -> R.drawable.ic_lock
    AutonomyMode.Moderate -> R.drawable.ic_nav_settings
    AutonomyMode.Advanced -> R.drawable.ic_bolt
}

/** Texto do que muda ao ir de [from] para [to]; nulo quando são o mesmo modo. */
@StringRes
private fun changeRes(from: AutonomyMode, to: AutonomyMode): Int? = when {
    from == to -> null
    from == AutonomyMode.Supervised && to == AutonomyMode.Moderate -> R.string.autonomy_change_sup_to_mod
    from == AutonomyMode.Supervised -> R.string.autonomy_change_sup_to_adv
    from == AutonomyMode.Moderate && to == AutonomyMode.Supervised -> R.string.autonomy_change_mod_to_sup
    from == AutonomyMode.Moderate -> R.string.autonomy_change_mod_to_adv
    to == AutonomyMode.Moderate -> R.string.autonomy_change_adv_to_mod
    else -> R.string.autonomy_change_adv_to_sup
}

/** Chip com cadeado e o nome do modo. Alvo de 48 dp; abre a escolha de autonomia da sessão. */
@Composable
fun AutonomyChip(mode: AutonomyMode, onClick: () -> Unit, modifier: Modifier = Modifier) {
    val colors = LensTheme.colors
    val shape = CircleShape
    val name = stringResource(mode.labelRes())
    val description = stringResource(R.string.autonomy_chip_desc, name)
    Row(
        modifier = modifier
            .testTag(TAG_CHIP)
            .defaultMinSize(minHeight = 48.dp)
            .clip(shape)
            .background(colors.surface)
            .border(1.dp, colors.divider, shape)
            .clickable(role = Role.Button, onClick = onClick)
            .semantics(mergeDescendants = true) { contentDescription = description }
            .padding(horizontal = 14.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Icon(
            painter = painterResource(R.drawable.ic_lock),
            contentDescription = null,
            tint = colors.text,
            modifier = Modifier.size(16.dp),
        )
        Text(text = name, style = LensTheme.type.caption, fontWeight = FontWeight.SemiBold, color = colors.text)
    }
}

/**
 * Escolha de autonomia da sessão, dentro do próprio painel (sem Dialog nem folha que dependa de Activity, para
 * funcionar no balão). "Usar nesta sessão" muda só esta sessão e fica fixo na base do painel: só o conteúdo
 * acima rola. "Usar como padrão" grava o padrão do projeto para sessões novas e exige um projeto.
 * [onUseAsDefault] devolve falso se nada foi gravado.
 *
 * [scrollMaxHeight] limita a área que rola (balão). Nulo: ela ocupa o espaço que o pai der (folha inferior).
 */
@Composable
fun AutonomyPanel(
    session: ChatSession,
    onUseInSession: (AutonomyMode) -> Unit,
    onUseAsDefault: (AutonomyMode) -> Boolean,
    modifier: Modifier = Modifier,
    compact: Boolean = false,
    scrollMaxHeight: Dp? = null,
) {
    val colors = LensTheme.colors
    var selectedKey by rememberSaveable(session.id, session.autonomy) { mutableStateOf(session.autonomy.storageKey) }
    val selected = AutonomyMode.fromStored(selectedKey)
    var savedDefaultKey by rememberSaveable(session.id) { mutableStateOf<String?>(null) }
    val projectLabel = session.projectName ?: session.projectId
    Column(modifier = modifier.fillMaxWidth().testTag(TAG_PANEL)) {
        val scrollModifier = if (scrollMaxHeight != null) Modifier.heightIn(max = scrollMaxHeight) else Modifier.weight(1f, fill = false)
        Column(modifier = scrollModifier.fillMaxWidth().verticalScroll(rememberScrollState())) {
            if (compact) {
                LensSectionTitle(stringResource(R.string.autonomy_title))
            } else {
                LensScreenTitle(text = stringResource(R.string.autonomy_title))
            }
            AutonomyMode.entries.forEachIndexed { index, mode ->
                if (index > 0) LensRowDivider()
                val current = mode == session.autonomy
                val supporting = stringResource(mode.descriptionRes()) +
                    if (current) " · " + stringResource(R.string.autonomy_state_current) else ""
                LensListRow(
                    headline = stringResource(mode.labelRes()),
                    supporting = supporting,
                    leading = { LensTile(icon = mode.iconRes()) },
                    trailing = { if (mode == selected) SelectedBadge() else ChevronGlyph() },
                    modifier = Modifier
                        .testTag(TAG_OPTION_PREFIX + mode.storageKey)
                        .selectable(selected = mode == selected, role = Role.RadioButton, onClick = { selectedKey = mode.storageKey }),
                    horizontalPadding = 0.dp,
                )
            }
            val change = changeRes(session.autonomy, selected)
            if (change != null) {
                Spacer(Modifier.height(12.dp))
                LensCard(modifier = Modifier.testTag(TAG_CHANGE)) {
                    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        Text(
                            text = stringResource(R.string.autonomy_change_header, stringResource(session.autonomy.labelRes())),
                            style = LensTheme.type.caption,
                            fontWeight = FontWeight.SemiBold,
                            color = colors.textSecondary,
                        )
                        Text(text = stringResource(change), style = LensTheme.type.body, color = colors.text)
                        LensCaption(
                            stringResource(
                                if (selected.ordinal < session.autonomy.ordinal) R.string.autonomy_reduce_note else R.string.autonomy_increase_note,
                            ),
                        )
                    }
                }
            }
            Spacer(Modifier.height(12.dp))
            LensNote(text = stringResource(R.string.autonomy_always_confirm))
            Spacer(Modifier.height(8.dp))
            LensCaption(stringResource(R.string.autonomy_no_tools), modifier = Modifier.testTag(TAG_NO_TOOLS))
            LensSectionTitle(stringResource(R.string.autonomy_preferences))
            if (projectLabel != null) {
                LensListRow(
                    headline = stringResource(R.string.autonomy_default_row, projectLabel),
                    supporting = stringResource(R.string.autonomy_default_row_support),
                    leading = { LensTile(icon = R.drawable.ic_nav_folder) },
                    trailing = { ChevronGlyph() },
                    onClick = { if (onUseAsDefault(selected)) savedDefaultKey = selected.storageKey },
                    modifier = Modifier.testTag(TAG_DEFAULT_ROW),
                    horizontalPadding = 0.dp,
                )
                savedDefaultKey?.let { key ->
                    LensCaption(
                        stringResource(R.string.autonomy_default_saved, projectLabel, stringResource(AutonomyMode.fromStored(key).labelRes())),
                        modifier = Modifier.testTag(TAG_DEFAULT_SAVED),
                    )
                }
            } else {
                LensListRow(
                    headline = stringResource(R.string.autonomy_default_row_no_project),
                    supporting = stringResource(R.string.autonomy_default_needs_project),
                    leading = { LensTile(icon = R.drawable.ic_nav_folder) },
                    modifier = Modifier.testTag(TAG_DEFAULT_ROW).alpha(0.6f).semantics(mergeDescendants = true) { disabled() },
                    horizontalPadding = 0.dp,
                )
            }
        }
        Spacer(Modifier.height(12.dp))
        LensPrimaryButton(
            text = stringResource(R.string.autonomy_use_session),
            onClick = { onUseInSession(selected) },
            icon = R.drawable.ic_check,
            modifier = Modifier.testTag(TAG_USE_SESSION),
        )
    }
}

/** [AutonomyPanel] em folha inferior, para a tela cheia. A conversa continua atrás e nada nela se perde. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun AutonomySheet(
    session: ChatSession,
    onUseInSession: (AutonomyMode) -> Unit,
    onUseAsDefault: (AutonomyMode) -> Boolean,
    onClose: () -> Unit,
) {
    ModalBottomSheet(
        onDismissRequest = onClose,
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
        containerColor = LensTheme.colors.background,
        contentColor = LensTheme.colors.text,
        shape = RoundedCornerShape(topStart = 30.dp, topEnd = 30.dp),
    ) {
        AutonomyPanel(
            session = session,
            onUseInSession = { mode ->
                onUseInSession(mode)
                onClose()
            },
            onUseAsDefault = onUseAsDefault,
            modifier = Modifier.weight(1f, fill = false).padding(start = 20.dp, end = 20.dp, bottom = 14.dp),
        )
    }
}

/**
 * Cartão de aprovação: só existe com um pedido pendente real da barreira, e a barreira só pede aprovação com
 * apresentação completa. Mostra a ação, o alvo, a diferença ou o comando e a consequência. A aprovação vale uma
 * vez e só para esta ação, e pede para segurar o botão: um toque solto não aprova.
 */
@Composable
fun ApprovalCard(view: EffectView, onApprove: () -> Unit, onReject: () -> Unit, modifier: Modifier = Modifier) {
    val colors = LensTheme.colors
    // Sem apresentação não há cartão: a barreira já bloqueia esse pedido; nunca se mostra "ação sem descrição".
    val presentation = view.presentation ?: return
    LensCard(modifier = modifier.testTag(TAG_APPROVAL_CARD)) {
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text(
                text = stringResource(R.string.approval_title),
                style = LensTheme.type.action,
                color = colors.approval,
            )
            Text(text = stringResource(R.string.approval_action, presentation.title), style = LensTheme.type.body, color = colors.text)
            Text(text = stringResource(R.string.approval_target, presentation.target), style = LensTheme.type.body, color = colors.text)
            LensCaption(stringResource(R.string.approval_detail_label))
            Text(
                text = presentation.detail,
                style = LensTheme.type.code,
                color = colors.text,
                modifier = Modifier
                    .fillMaxWidth()
                    .background(colors.navigation, RoundedCornerShape(10.dp))
                    .padding(10.dp),
            )
            Text(
                text = stringResource(R.string.approval_consequence, presentation.consequence),
                style = LensTheme.type.body,
                color = colors.text,
            )
            // Outro pedido no mesmo lugar começa do zero: o dedo que já estava na tela não aprova o seguinte.
            key(view.id, view.fingerprint) {
                LensHoldButton(
                    action = stringResource(R.string.approval_approve),
                    text = stringResource(R.string.approval_hold),
                    hint = stringResource(R.string.approval_once),
                    onConfirm = onApprove,
                    modifier = Modifier.testTag(TAG_APPROVE),
                )
            }
            LensSecondaryButton(
                text = stringResource(R.string.approval_reject),
                onClick = onReject,
                modifier = Modifier.testTag(TAG_REJECT),
            )
        }
    }
}

/**
 * Operação já enviada que ainda não terminou ou cujo resultado é desconhecido. Mostra título, alvo e estado. O
 * botão de cancelar aparece só quando o executor sabe cancelar. Incerta diz que nada será repetido sozinha.
 */
@Composable
fun OperationCard(view: EffectView, onCancel: () -> Unit, modifier: Modifier = Modifier) {
    val colors = LensTheme.colors
    val presentation = view.presentation
    LensCard(modifier = modifier.testTag(TAG_OPERATION_CARD)) {
        Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text(text = stringResource(R.string.operation_title), style = LensTheme.type.action, color = colors.text)
            Text(
                text = stringResource(R.string.approval_action, presentation?.title ?: stringResource(R.string.operation_untitled)),
                style = LensTheme.type.body,
                color = colors.text,
            )
            if (presentation != null) {
                Text(text = stringResource(R.string.approval_target, presentation.target), style = LensTheme.type.body, color = colors.text)
            }
            Text(
                text = stringResource(operationStateRes(view.state)),
                style = LensTheme.type.caption,
                fontWeight = FontWeight.SemiBold,
                color = colors.textSecondary,
                modifier = Modifier.testTag(TAG_OPERATION_STATE),
            )
            if (view.state == EffectState.Uncertain) {
                LensCaption(stringResource(R.string.operation_uncertain_note))
            }
            if (view.cancellable) {
                LensSecondaryButton(
                    text = stringResource(R.string.operation_cancel),
                    onClick = onCancel,
                    modifier = Modifier.testTag(TAG_CANCEL_OPERATION),
                )
            }
        }
    }
}

@StringRes
private fun operationStateRes(state: EffectState): Int = when (state) {
    EffectState.Cancelling -> R.string.operation_state_cancelling
    EffectState.Uncertain -> R.string.operation_state_uncertain
    else -> R.string.operation_state_running
}

@Composable
private fun SelectedBadge(size: Dp = 28.dp) {
    val colors = LensTheme.colors
    Box(
        modifier = Modifier
            .size(size)
            .clip(RoundedCornerShape(8.dp))
            .background(colors.success.copy(alpha = 0.18f)),
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            painter = painterResource(R.drawable.ic_check),
            contentDescription = null,
            tint = colors.success,
            modifier = Modifier.size(16.dp),
        )
    }
}

@Composable
private fun ChevronGlyph() {
    Icon(
        painter = painterResource(R.drawable.ic_arrow_right),
        contentDescription = null,
        tint = LensTheme.colors.textSecondary,
        modifier = Modifier.height(16.dp),
    )
}

const val TAG_CHIP = "autonomy-chip"
const val TAG_PANEL = "autonomy-panel"
const val TAG_OPTION_PREFIX = "autonomy-option-"
const val TAG_CHANGE = "autonomy-change"
const val TAG_NO_TOOLS = "autonomy-no-tools"
const val TAG_DEFAULT_ROW = "autonomy-default-row"
const val TAG_DEFAULT_SAVED = "autonomy-default-saved"
const val TAG_USE_SESSION = "autonomy-use-session"
const val TAG_APPROVAL_CARD = "approval-card"
const val TAG_APPROVE = "approval-approve"
const val TAG_REJECT = "approval-reject"
const val TAG_OPERATION_CARD = "operation-card"
const val TAG_OPERATION_STATE = "operation-state"
const val TAG_CANCEL_OPERATION = "operation-cancel"
