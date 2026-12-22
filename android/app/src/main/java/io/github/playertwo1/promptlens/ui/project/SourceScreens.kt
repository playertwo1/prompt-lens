package io.github.playertwo1.promptlens.ui.project

import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.IntentSenderRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.project.ProjectRef
import io.github.playertwo1.promptlens.sources.DriveAccount
import io.github.playertwo1.promptlens.sources.DriveDisconnect
import io.github.playertwo1.promptlens.sources.GitHubLinker
import io.github.playertwo1.promptlens.sources.GitHubStep
import io.github.playertwo1.promptlens.sources.SourceKind
import io.github.playertwo1.promptlens.sources.DriveChoice
import io.github.playertwo1.promptlens.sources.DriveClient
import io.github.playertwo1.promptlens.sources.DriveFailure
import io.github.playertwo1.promptlens.sources.DriveFlow
import io.github.playertwo1.promptlens.sources.ProjectSources
import io.github.playertwo1.promptlens.sources.SourceRef
import io.github.playertwo1.promptlens.sources.SourceState
import io.github.playertwo1.promptlens.sources.SourceStoreLoadState
import io.github.playertwo1.promptlens.sources.endsAccess
import io.github.playertwo1.promptlens.ui.agent.clockTime
import io.github.playertwo1.promptlens.ui.agent.dayName
import io.github.playertwo1.promptlens.ui.components.LensCaption
import io.github.playertwo1.promptlens.ui.components.LensCard
import io.github.playertwo1.promptlens.ui.components.LensChip
import io.github.playertwo1.promptlens.ui.components.LensListRow
import io.github.playertwo1.promptlens.ui.components.LensNote
import io.github.playertwo1.promptlens.ui.components.LensPrimaryButton
import io.github.playertwo1.promptlens.ui.components.LensProgress
import io.github.playertwo1.promptlens.ui.components.LensTile
import io.github.playertwo1.promptlens.ui.editor.LensScreenTitle
import io.github.playertwo1.promptlens.ui.theme.LensTheme
import kotlinx.coroutines.launch

/** Voltar na tela de fontes: durante a escolha de documentos, desiste dela; fora disso, sai da tela. */
@Composable
internal fun rememberSourcesBack(sources: ProjectSources, gitHub: GitHubLinker, onLeave: () -> Unit): () -> Unit {
    val flow by sources.flow.collectAsStateWithLifecycle()
    val link by gitHub.state.collectAsStateWithLifecycle()
    val step = when {
        flow is DriveFlow.Choosing -> sources::cancelFlow
        link.step != GitHubStep.Closed -> gitHub::back
        else -> null
    }
    BackHandler(enabled = step != null) { step?.invoke() }
    return step ?: onLeave
}

/** Abre a tela oficial do Google quando a conexão pedir e devolve a resposta. */
@Composable
internal fun DriveConsentHost(sources: ProjectSources, projectId: String) {
    val flow by sources.flow.collectAsStateWithLifecycle()
    val project by rememberUpdatedState(projectId)
    var ticket by rememberSaveable { mutableStateOf<String?>(null) }
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.StartIntentSenderForResult()) { result ->
        sources.finish(project, result.data, ticket)
    }
    val working = (flow as? DriveFlow.Working)?.takeIf { it.projectId == projectId }
    val prompt = working?.prompt
    LaunchedEffect(prompt) {
        val sender = prompt?.sender ?: return@LaunchedEffect
        ticket = working.ticket
        sources.promptShown()
        launcher.launch(IntentSenderRequest.Builder(sender).build())
    }
}

/** Fontes de um projeto (A08) e, durante a conexão, os documentos escolhidos no Drive (A09). */
@Composable
internal fun ProjectSourcesContent(
    sources: ProjectSources,
    gitHub: GitHubLinker,
    project: ProjectRef?,
    projectId: String,
    onOpenSource: (String) -> Unit,
) {
    val flow by sources.flow.collectAsStateWithLifecycle()
    DriveConsentHost(sources, projectId)
    val choosing = (flow as? DriveFlow.Choosing)?.takeIf { it.projectId == projectId }
    if (choosing != null) {
        DrivePickContent(
            projectName = project?.name.orEmpty(),
            account = choosing.account,
            choices = choosing.choices,
            onToggle = sources::toggle,
            onLink = sources::linkChosen,
        )
        return
    }
    val link by gitHub.state.collectAsStateWithLifecycle()
    if (link.step != GitHubStep.Closed && link.projectId == projectId) {
        GitHubLinkContent(gitHub, link, projectName = project?.name.orEmpty())
        return
    }

    val state by sources.state.collectAsStateWithLifecycle()
    val health by sources.health.collectAsStateWithLifecycle()
    val accounts by sources.driveAccounts.collectAsStateWithLifecycle()
    val linked = state.sources.filter { it.projectId == projectId }
    val folder = project?.takeIf { it.hasFolder }
    val count = linked.size + if (folder != null) 1 else 0

    LensScreenTitle(text = project?.name ?: stringResource(R.string.area_projetos))
    when (state.loadState) {
        SourceStoreLoadState.Ready -> Unit
        is SourceStoreLoadState.RecoveredFromCorrupt ->
            LensNote(stringResource(R.string.sources_recovered), Modifier.padding(bottom = 12.dp), LensTheme.colors.approval)
        is SourceStoreLoadState.FutureSchema, SourceStoreLoadState.Unreadable ->
            LensNote(stringResource(R.string.sources_read_only), Modifier.padding(bottom = 12.dp), LensTheme.colors.approval)
    }
    GroupHeader(
        text = stringResource(R.string.sources_here),
        detail = if (count > 0) pluralStringResource(R.plurals.sources_count, count, count) else null,
    )
    if (folder != null) {
        LensListRow(
            headline = stringResource(R.string.sources_local_folder),
            supporting = folder.name,
            leading = { LensTile(R.drawable.ic_nav_folder) },
            horizontalPadding = 0.dp,
        )
    }
    linked.forEachIndexed { index, source ->
        if (index > 0 || folder != null) RowDivider()
        SourceRow(source, health[source.id], onClick = { onOpenSource(source.id) })
    }
    if (count == 0) LensCaption(stringResource(R.string.sources_empty), Modifier.padding(vertical = 8.dp))

    LensCaption(stringResource(R.string.sources_add), Modifier.padding(top = 24.dp, bottom = 10.dp))
    val working = (flow as? DriveFlow.Working)?.projectId == projectId
    LensCard {
        Text(stringResource(R.string.drive_title), style = LensTheme.type.action, color = LensTheme.colors.text)
        Spacer(Modifier.height(6.dp))
        Text(stringResource(R.string.drive_body), style = LensTheme.type.body, color = LensTheme.colors.text)
        Spacer(Modifier.height(14.dp))
        if (working) {
            LensCaption(stringResource(R.string.drive_working), Modifier.padding(bottom = 8.dp))
            LensProgress(fraction = null)
            TextButton(onClick = sources::cancelFlow) { Text(stringResource(R.string.action_cancel)) }
        } else {
            LensPrimaryButton(
                text = stringResource(if (accounts.isEmpty()) R.string.drive_connect else R.string.drive_choose_more),
                onClick = { sources.connect(projectId) },
                enabled = !state.isReadOnly,
                icon = R.drawable.ic_plus,
            )
        }
    }
    (flow as? DriveFlow.Failed)?.takeIf { it.projectId == projectId }?.let { failed ->
        LensNote(stringResource(failed.reason.message()), Modifier.padding(top = 12.dp), LensTheme.colors.error)
    }
    GitHubCard(gitHub, enabled = !state.isReadOnly && !working, onOpen = { gitHub.open(projectId) })
    LensNote(stringResource(R.string.sources_note), Modifier.padding(top = 16.dp))
    if (accounts.isNotEmpty()) DriveAccountsSection(sources, accounts)
    GitHubAccountsSection(gitHub)
    Spacer(Modifier.height(20.dp))
}

@Composable
private fun SourceRow(source: SourceRef, state: SourceState?, onClick: () -> Unit) {
    val read = source.readAt?.let { stringResource(R.string.source_read_at, dayName(it, System.currentTimeMillis()), clockTime(it)) }
        ?: stringResource(R.string.source_never_read)
    val blocked = state?.endsAccess() == true
    LensListRow(
        headline = source.name,
        supporting = if (blocked) {
            stringResource(R.string.source_row_blocked)
        } else {
            stringResource(R.string.source_row, sourceOrigin(source), shortRevision(source.revision)) + "\n" + read
        },
        leading = { LensTile(if (blocked) R.drawable.ic_lock else source.kind.icon()) },
        trailing = { RowArrow() },
        onClick = onClick,
        horizontalPadding = 0.dp,
    )
}

/** Tipo do documento no Drive, ou repositório e branch no GitHub. */
@Composable
private fun sourceOrigin(source: SourceRef): String = when (source.kind) {
    SourceKind.Drive -> stringResource(kindLabel(source.mimeType))
    SourceKind.GitHub -> listOfNotNull(source.container, source.branch).joinToString(" · ")
}

internal fun SourceKind.icon(): Int = if (this == SourceKind.GitHub) R.drawable.ic_branch else R.drawable.ic_file

internal fun SourceKind.title(): Int = if (this == SourceKind.GitHub) R.string.gh_title else R.string.drive_title

/** Documentos devolvidos pelo seletor oficial (A09): nada é vinculado antes do botão. */
@Composable
internal fun DrivePickContent(
    projectName: String,
    account: DriveAccount,
    choices: List<DriveChoice>,
    onToggle: (String) -> Unit,
    onLink: () -> Unit,
) {
    Row(
        modifier = Modifier.fillMaxWidth().padding(top = 8.dp),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        LensChip(label = projectName, icon = R.drawable.ic_nav_folder, modifier = Modifier.weight(1f, fill = false))
        Spacer(Modifier.size(8.dp))
        LensChip(label = account.name, icon = R.drawable.ic_user, modifier = Modifier.weight(1f, fill = false))
    }
    LensScreenTitle(text = stringResource(R.string.drive_pick_title))
    GroupHeader(text = stringResource(R.string.drive_pick_group))
    choices.forEachIndexed { index, choice ->
        if (index > 0) RowDivider()
        val problem = stateMessage(choice.state)
        LensListRow(
            headline = choice.item?.name?.takeIf { it.isNotBlank() } ?: stringResource(R.string.source_kind_other),
            supporting = if (problem != null) stringResource(problem) else stringResource(kindLabel(choice.item?.mimeType.orEmpty())),
            leading = {
                LensTile(
                    icon = if (choice.selected) R.drawable.ic_check else R.drawable.ic_file,
                    tint = if (choice.selected) LensTheme.colors.accent else LensTheme.colors.text,
                )
            },
            modifier = Modifier.toggleable(
                value = choice.selected,
                enabled = choice.linkable,
                role = Role.Checkbox,
                onValueChange = { onToggle(choice.fileId) },
            ),
            horizontalPadding = 0.dp,
        )
    }
    LensCaption(stringResource(R.string.drive_access_group), Modifier.padding(top = 24.dp, bottom = 10.dp))
    LensCard {
        Text(stringResource(R.string.drive_access_title), style = LensTheme.type.action, color = LensTheme.colors.text)
        Spacer(Modifier.height(6.dp))
        Text(stringResource(R.string.drive_access_body), style = LensTheme.type.body, color = LensTheme.colors.text)
    }
    val selected = choices.count { it.selected }
    LensPrimaryButton(
        text = pluralStringResource(R.plurals.drive_link, selected, selected),
        onClick = onLink,
        enabled = selected > 0,
        icon = R.drawable.ic_check,
        modifier = Modifier.padding(vertical = 18.dp),
    )
}

@Composable
private fun DriveAccountsSection(sources: ProjectSources, accounts: List<DriveAccount>) {
    val scope = rememberCoroutineScope()
    var leavingId by rememberSaveable { mutableStateOf<String?>(null) }
    var problem by rememberSaveable { mutableStateOf<DriveDisconnect?>(null) }
    LensCaption(stringResource(R.string.drive_accounts), Modifier.padding(top = 24.dp))
    accounts.forEach { account ->
        LensListRow(
            headline = account.name,
            supporting = account.email,
            leading = { LensTile(R.drawable.ic_user) },
            trailing = {
                TextButton(onClick = { leavingId = account.id }) { Text(stringResource(R.string.drive_disconnect)) }
            },
            horizontalPadding = 0.dp,
        )
    }
    when (problem) {
        DriveDisconnect.Unconfirmed ->
            LensNote(stringResource(R.string.drive_disconnect_unconfirmed), borderColor = LensTheme.colors.approval)
        DriveDisconnect.NotSaved -> LensNote(stringResource(R.string.source_disconnect_not_saved), borderColor = LensTheme.colors.error)
        DriveDisconnect.Done, null -> Unit
    }
    accounts.firstOrNull { it.id == leavingId }?.let { account ->
        ConfirmDialog(
            title = stringResource(R.string.drive_disconnect_title),
            body = stringResource(R.string.drive_disconnect_body),
            confirm = stringResource(R.string.drive_disconnect),
            onConfirm = {
                leavingId = null
                scope.launch { problem = sources.disconnect(account) }
            },
            onDismiss = { leavingId = null },
        )
    }
}

@Composable
internal fun ConfirmDialog(title: String, body: String, confirm: String, onConfirm: () -> Unit, onDismiss: () -> Unit) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(title) },
        text = { Text(body) },
        confirmButton = { TextButton(onClick = onConfirm) { Text(confirm) } },
        dismissButton = { TextButton(onClick = onDismiss) { Text(stringResource(R.string.action_cancel)) } },
    )
}

/** Legenda de grupo com um detalhe curto à direita, como em "2 FONTES". */
@Composable
internal fun GroupHeader(text: String, detail: String? = null) {
    Row(
        modifier = Modifier.fillMaxWidth().padding(top = 12.dp, bottom = 6.dp),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        LensCaption(text)
        if (detail != null) {
            Text(detail, style = LensTheme.type.caption.copy(fontFamily = FontFamily.Monospace), color = LensTheme.colors.accent)
        }
    }
}

/** Divisória alinhada ao texto da linha, depois do ícone. */
@Composable
internal fun RowDivider() = HorizontalDivider(Modifier.padding(start = 54.dp), color = LensTheme.colors.divider)

@Composable
internal fun RowArrow() = Icon(
    painter = painterResource(R.drawable.ic_arrow_right),
    contentDescription = null,
    tint = LensTheme.colors.textSecondary,
    modifier = Modifier.size(18.dp),
)

/** Revisão curta para leitura: números do Drive inteiros, identificadores longos só com o começo. */
internal fun shortRevision(revision: String): String = if (revision.length <= 10) revision else revision.take(7)

internal fun kindLabel(mimeType: String): Int = when {
    mimeType == DriveClient.MIME_GOOGLE_DOC -> R.string.source_kind_doc
    mimeType == DriveClient.MIME_GOOGLE_SHEET -> R.string.source_kind_sheet
    mimeType == DriveClient.MIME_GOOGLE_SLIDES -> R.string.source_kind_slides
    DriveClient.isPlainTextMime(mimeType) -> R.string.source_kind_text
    else -> R.string.source_kind_other
}

/** Explicação de um estado que impede a leitura. Nulo quando está tudo certo. */
internal fun stateMessage(state: SourceState): Int? = when (state) {
    SourceState.Ok -> null
    is SourceState.Offline -> R.string.source_offline_none
    SourceState.Revoked, SourceState.ReauthRequired -> R.string.source_blocked_reauth
    SourceState.Removed -> R.string.source_blocked_removed
    SourceState.NoAccess -> R.string.source_blocked_access
    SourceState.Unsupported -> R.string.source_unsupported
    SourceState.TooLarge -> R.string.source_too_large
    is SourceState.RateLimited -> R.string.source_rate_limited
    is SourceState.Failed -> R.string.source_failed
}

internal fun DriveFailure.message(): Int = when (this) {
    DriveFailure.NotConfigured -> R.string.drive_fail_not_configured
    DriveFailure.Unavailable -> R.string.drive_fail_unavailable
    DriveFailure.Offline -> R.string.drive_fail_offline
    DriveFailure.NothingPicked -> R.string.drive_fail_nothing
    DriveFailure.WrongAccount -> R.string.drive_fail_account
    DriveFailure.SaveFailed -> R.string.drive_fail_save
    DriveFailure.Unexpected -> R.string.drive_fail_unexpected
}
