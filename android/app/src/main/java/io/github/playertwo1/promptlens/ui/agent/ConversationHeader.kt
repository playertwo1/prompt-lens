package io.github.playertwo1.promptlens.ui.agent

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.agent.AgentModel
import io.github.playertwo1.promptlens.agent.AgentRole
import io.github.playertwo1.promptlens.agent.AgentUseCases
import io.github.playertwo1.promptlens.agent.ChatSession
import io.github.playertwo1.promptlens.agent.ModelsResult
import io.github.playertwo1.promptlens.ui.components.LensCaption
import io.github.playertwo1.promptlens.ui.components.LensChip
import io.github.playertwo1.promptlens.ui.components.LensIconButton
import io.github.playertwo1.promptlens.ui.components.LensListRow
import io.github.playertwo1.promptlens.ui.components.LensNote
import io.github.playertwo1.promptlens.ui.components.LensPrimaryButton
import io.github.playertwo1.promptlens.ui.components.LensProgress
import io.github.playertwo1.promptlens.ui.components.LensSecondaryButton
import io.github.playertwo1.promptlens.ui.components.LensSectionTitle
import io.github.playertwo1.promptlens.ui.components.LensTile
import io.github.playertwo1.promptlens.ui.theme.LensTheme

/** Projeto (ou sessão privada), favorito e exclusão, acima da conversa (A02). */
@Composable
internal fun ConversationHeader(
    session: ChatSession,
    onFavorite: () -> Unit,
    onDelete: () -> Unit,
    onSwarm: (() -> Unit)? = null,
) {
    var confirmDelete by remember(session.id) { mutableStateOf(false) }
    Row(
        verticalAlignment = Alignment.CenterVertically,
        modifier = Modifier.fillMaxWidth().padding(bottom = 6.dp),
    ) {
        Row(modifier = Modifier.weight(1f), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            if (session.isPrivate) {
                LensChip(label = stringResource(R.string.conversa_private_chip), icon = R.drawable.ic_lock)
            }
            LensChip(
                label = session.projectName ?: stringResource(R.string.send_dialog_project_none),
                icon = R.drawable.ic_nav_folder,
                modifier = Modifier.weight(1f, fill = false),
            )
        }
        if (onSwarm != null) {
            LensIconButton(
                painter = painterResource(R.drawable.ic_grid),
                contentDescription = stringResource(R.string.conversa_swarm),
                onClick = onSwarm,
                tint = LensTheme.colors.textSecondary,
            )
        }
        if (!session.isPrivate) {
            LensIconButton(
                painter = painterResource(if (session.favorite) R.drawable.ic_star_filled else R.drawable.ic_star),
                contentDescription = stringResource(if (session.favorite) R.string.conversa_unfavorite else R.string.conversa_favorite),
                onClick = onFavorite,
                tint = if (session.favorite) LensTheme.colors.accent else LensTheme.colors.textSecondary,
            )
        }
        LensIconButton(
            painter = painterResource(R.drawable.ic_trash),
            contentDescription = stringResource(R.string.conversa_delete),
            onClick = { confirmDelete = true },
            tint = LensTheme.colors.textSecondary,
        )
    }
    if (confirmDelete) {
        AlertDialog(
            onDismissRequest = { confirmDelete = false },
            title = { Text(stringResource(R.string.conversa_delete_title)) },
            text = { Text(stringResource(R.string.conversa_delete_body)) },
            confirmButton = {
                TextButton(onClick = {
                    confirmDelete = false
                    onDelete()
                }) { Text(stringResource(R.string.conversa_delete_confirm)) }
            },
            dismissButton = {
                TextButton(onClick = { confirmDelete = false }) { Text(stringResource(R.string.action_cancel)) }
            },
        )
    }
}

/** Dia à esquerda e hora em mono à direita. */
@Composable
internal fun TimeHeader(at: Long) {
    val now = remember(at) { System.currentTimeMillis() }
    Row(
        modifier = Modifier.fillMaxWidth().semantics(mergeDescendants = true) { heading() },
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        LensCaption(dayName(at, now))
        Text(text = clockTime(at), style = LensTheme.type.code.copy(lineHeight = LensTheme.type.caption.lineHeight), color = LensTheme.colors.accent)
    }
}

/**
 * Troca explícita de conta ou modelo. Primeiro a escolha, depois a prévia do que passa a seguir para o novo
 * destino. Nada muda antes de "Trocar e continuar".
 */
@Composable
internal fun SwitchTargetPanel(
    useCases: AgentUseCases,
    session: ChatSession,
    onDone: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val ready by useCases.readyAccounts().collectAsStateWithLifecycle(initialValue = emptyList())
    var account by remember(session.id) { mutableStateOf(session.account) }
    var model by remember(session.id, account) { mutableStateOf<AgentModel?>(null) }
    var models by remember(session.id) { mutableStateOf<ModelsResult?>(null) }
    var failed by remember(session.id) { mutableStateOf(false) }
    var attempt by remember { mutableIntStateOf(0) }
    val usable = ready.any { it.ref == account }
    LaunchedEffect(account, usable, attempt) {
        models = null
        if (usable) models = useCases.modelsOf(account)
    }
    val chosen = model
    val turns = remember(session.revision) { useCases.store.transferPreview(session) }
    val omitted = remember(session.revision) { useCases.store.omittedHistoryCount(session) }
    Column(modifier = modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        LazyColumn(modifier = Modifier.weight(1f).fillMaxWidth()) {
            if (chosen == null) {
                item { LensSectionTitle(text = stringResource(R.string.switch_account_title)) }
                if (ready.isEmpty()) item { LensCaption(stringResource(R.string.contas_none_connected)) }
                items(ready, key = { "conta-${it.ref.providerId}-${it.ref.accountId}" }) { item ->
                    LensListRow(
                        headline = item.displayName,
                        supporting = if (item.ref == session.account) stringResource(R.string.switch_current) else null,
                        horizontalPadding = 0.dp,
                        leading = { LensTile(icon = R.drawable.ic_user) },
                        trailing = { if (item.ref == account) CheckIcon() },
                        onClick = { account = item.ref },
                    )
                }
                if (usable) {
                    item { LensSectionTitle(text = stringResource(R.string.switch_model_title)) }
                    when (val state = models) {
                        null -> item { LensProgress(fraction = null) }
                        is ModelsResult.Failed -> item {
                            LensNote(text = stringResource(agentFailureMessage(state.failure)), borderColor = LensTheme.colors.error)
                            LensSecondaryButton(text = stringResource(R.string.contas_models_retry), onClick = { attempt++ })
                        }
                        is ModelsResult.Loaded -> items(state.models, key = { "modelo-${it.id}" }) { item ->
                            val current = account == session.account && item.id == session.modelId
                            LensListRow(
                                headline = item.name,
                                supporting = if (current) stringResource(R.string.switch_current) else item.id,
                                horizontalPadding = 0.dp,
                                trailing = { if (current) CheckIcon() else ChevronIcon() },
                                onClick = if (current) null else ({ model = item }),
                            )
                        }
                    }
                }
            } else {
                item {
                    LensSectionTitle(
                        text = stringResource(
                            R.string.switch_preview_title,
                            ready.firstOrNull { it.ref == account }?.displayName.orEmpty(),
                            chosen.name,
                        ),
                    )
                    LensCaption(
                        if (turns.isEmpty()) {
                            stringResource(R.string.switch_preview_empty)
                        } else {
                            pluralStringResource(R.plurals.switch_preview_count, turns.size, turns.size)
                        },
                    )
                    if (omitted > 0) LensCaption(stringResource(R.string.conversa_history_omitted, omitted))
                }
                items(turns) { turn ->
                    Column(modifier = Modifier.padding(top = 12.dp)) {
                        LensCaption(stringResource(if (turn.role == AgentRole.User) R.string.switch_role_user else R.string.switch_role_agent))
                        Text(
                            text = turn.text,
                            style = LensTheme.type.body,
                            color = LensTheme.colors.text,
                            maxLines = 6,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            }
        }
        if (failed) LensNote(text = stringResource(R.string.switch_failed), borderColor = LensTheme.colors.error)
        if (chosen != null) {
            LensPrimaryButton(
                text = stringResource(R.string.switch_confirm),
                onClick = {
                    if (useCases.store.switchTarget(session.id, account, chosen.id, chosen.name)) onDone() else failed = true
                },
            )
        }
        LensSecondaryButton(
            text = stringResource(if (chosen == null) R.string.action_cancel else R.string.action_back),
            onClick = {
                failed = false
                if (chosen == null) onDone() else model = null
            },
        )
    }
}
