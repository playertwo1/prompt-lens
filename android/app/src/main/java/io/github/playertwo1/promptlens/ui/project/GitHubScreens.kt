package io.github.playertwo1.promptlens.ui.project

import android.text.format.Formatter
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.agent.LoginFlow
import io.github.playertwo1.promptlens.core.redactSecretsDetailed
import io.github.playertwo1.promptlens.github.GitHubDeviceCodePrompt
import io.github.playertwo1.promptlens.skills.DiffKind
import io.github.playertwo1.promptlens.skills.DiffLine
import io.github.playertwo1.promptlens.skills.lineDiff
import io.github.playertwo1.promptlens.sources.GitHubEntry
import io.github.playertwo1.promptlens.sources.GitHubFailure
import io.github.playertwo1.promptlens.sources.GitHubLinkState
import io.github.playertwo1.promptlens.sources.GitHubLinker
import io.github.playertwo1.promptlens.sources.GitHubSourceAccount
import io.github.playertwo1.promptlens.sources.GitHubStep
import io.github.playertwo1.promptlens.sources.ProjectSources
import io.github.playertwo1.promptlens.sources.SourceRef
import io.github.playertwo1.promptlens.sources.SourceUpdate
import io.github.playertwo1.promptlens.ui.agent.CheckIcon
import io.github.playertwo1.promptlens.ui.components.LensCaption
import io.github.playertwo1.promptlens.ui.components.LensCard
import io.github.playertwo1.promptlens.ui.components.LensChip
import io.github.playertwo1.promptlens.ui.components.LensFilterChip
import io.github.playertwo1.promptlens.ui.components.LensListRow
import io.github.playertwo1.promptlens.ui.components.LensNote
import io.github.playertwo1.promptlens.ui.components.LensPrimaryButton
import io.github.playertwo1.promptlens.ui.components.LensProgress
import io.github.playertwo1.promptlens.ui.components.LensSecondaryButton
import io.github.playertwo1.promptlens.ui.components.LensTile
import io.github.playertwo1.promptlens.ui.editor.LensScreenTitle
import io.github.playertwo1.promptlens.ui.skills.DiffLines
import io.github.playertwo1.promptlens.ui.theme.LensTheme
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** Entrada do GitHub na tela de fontes (A08). */
@Composable
internal fun GitHubCard(gitHub: GitHubLinker, enabled: Boolean, onOpen: () -> Unit) {
    val accounts by gitHub.accounts.collectAsStateWithLifecycle()
    LensCard(modifier = Modifier.padding(top = 12.dp)) {
        Text(stringResource(R.string.gh_title), style = LensTheme.type.action, color = LensTheme.colors.text)
        Spacer(Modifier.height(6.dp))
        Text(stringResource(R.string.gh_body), style = LensTheme.type.body, color = LensTheme.colors.text)
        Spacer(Modifier.height(14.dp))
        LensSecondaryButton(
            text = stringResource(if (accounts.isEmpty()) R.string.gh_connect else R.string.gh_link_repo),
            onClick = onOpen,
            enabled = enabled,
            icon = R.drawable.ic_branch,
        )
    }
}

@Composable
internal fun GitHubAccountsSection(gitHub: GitHubLinker) {
    val accounts by gitHub.accounts.collectAsStateWithLifecycle()
    val scope = rememberCoroutineScope()
    var leavingId by rememberSaveable { mutableStateOf<String?>(null) }
    var notSaved by rememberSaveable { mutableStateOf(false) }
    if (accounts.isEmpty()) return
    LensCaption(stringResource(R.string.gh_accounts), Modifier.padding(top = 24.dp))
    accounts.forEach { account ->
        LensListRow(
            headline = account.login,
            supporting = stringResource(R.string.gh_account_detail),
            leading = { LensTile(R.drawable.ic_user) },
            trailing = {
                TextButton(onClick = { leavingId = account.id }) { Text(stringResource(R.string.drive_disconnect)) }
            },
            horizontalPadding = 0.dp,
        )
    }
    if (notSaved) LensNote(stringResource(R.string.source_disconnect_not_saved), borderColor = LensTheme.colors.error)
    accounts.firstOrNull { it.id == leavingId }?.let { account ->
        ConfirmDialog(
            title = stringResource(R.string.drive_disconnect_title),
            body = stringResource(R.string.gh_disconnect_body),
            confirm = stringResource(R.string.drive_disconnect),
            onConfirm = {
                leavingId = null
                scope.launch { notSaved = !gitHub.disconnect(account) }
            },
            onDismiss = { leavingId = null },
        )
    }
}

/** Etapas do vínculo: login, repositório (A11) e arquivos (A12). */
@Composable
internal fun GitHubLinkContent(gitHub: GitHubLinker, state: GitHubLinkState, projectName: String) {
    when (state.step) {
        GitHubStep.Closed -> Unit
        GitHubStep.SignIn -> SignIn(gitHub, state)
        GitHubStep.Repositories -> Repositories(gitHub, state)
        GitHubStep.Files -> Files(gitHub, state, projectName)
    }
    Spacer(Modifier.height(20.dp))
}

/** Falha e progresso ficam no mesmo lugar em todas as etapas. */
@Composable
private fun Status(state: GitHubLinkState) {
    state.failure?.let { LensNote(stringResource(it.message()), Modifier.padding(vertical = 10.dp), LensTheme.colors.error) }
    if (state.loading) {
        LensCaption(stringResource(R.string.gh_loading), Modifier.padding(top = 10.dp, bottom = 8.dp))
        LensProgress(fraction = null)
    }
}

@Composable
private fun SignIn(gitHub: GitHubLinker, state: GitHubLinkState) {
    LensScreenTitle(text = stringResource(R.string.gh_sign_in_title))
    val prompt = state.prompt
    if (prompt != null) {
        DeviceCode(prompt, onCancel = gitHub::cancelSignIn)
        return
    }
    // Só na memória da tela: o token não entra em estado salvo.
    var token by remember { mutableStateOf("") }
    Text(stringResource(R.string.gh_sign_in_body), style = LensTheme.type.body, color = LensTheme.colors.text)
    Status(state)
    if (gitHub.canUseBrowser) {
        LensPrimaryButton(
            text = stringResource(R.string.gh_browser),
            onClick = gitHub::signIn,
            enabled = !state.loading,
            icon = R.drawable.ic_branch,
            modifier = Modifier.padding(top = 16.dp),
        )
    } else {
        LensNote(stringResource(R.string.gh_fail_not_configured), Modifier.padding(top = 16.dp), LensTheme.colors.approval)
    }
    LensCaption(stringResource(R.string.gh_token_group), Modifier.padding(top = 24.dp, bottom = 10.dp))
    LensCard {
        Text(stringResource(R.string.gh_token_body), style = LensTheme.type.body, color = LensTheme.colors.text)
        Spacer(Modifier.height(12.dp))
        LineField(token, { token = it }, stringResource(R.string.gh_token_label), secret = true)
        Spacer(Modifier.height(12.dp))
        LensSecondaryButton(
            text = stringResource(R.string.gh_token_use),
            onClick = {
                gitHub.useToken(token)
                token = ""
            },
            enabled = token.isNotBlank() && !state.loading,
        )
    }
}

@Composable
private fun DeviceCode(prompt: GitHubDeviceCodePrompt, onCancel: () -> Unit) {
    val context = LocalContext.current
    LensCaption(stringResource(R.string.gh_code_title), Modifier.padding(bottom = 10.dp))
    LensCard {
        Text(
            text = prompt.userCode,
            style = LensTheme.type.title.copy(fontFamily = FontFamily.Monospace),
            color = LensTheme.colors.accent,
        )
        Spacer(Modifier.height(6.dp))
        LensCaption(prompt.verificationUri)
    }
    LensPrimaryButton(
        text = stringResource(R.string.gh_code_open),
        onClick = { LoginFlow.openBrowser(context, prompt.verificationUri) },
        modifier = Modifier.padding(top = 16.dp, bottom = 16.dp),
    )
    LensCaption(stringResource(R.string.gh_code_wait), Modifier.padding(bottom = 8.dp))
    LensProgress(fraction = null)
    TextButton(onClick = onCancel) { Text(stringResource(R.string.action_cancel)) }
}

@Composable
private fun Repositories(gitHub: GitHubLinker, state: GitHubLinkState) {
    val accounts by gitHub.accounts.collectAsStateWithLifecycle()
    LensScreenTitle(text = stringResource(R.string.gh_repos_title))
    AccountChips(state, accounts, onUse = gitHub::use, onOther = gitHub::changeAccount)
    if (state.account?.canWrite == true) LensCaption(stringResource(R.string.gh_scope_write), Modifier.padding(top = 10.dp))

    LensCaption(stringResource(R.string.gh_repos_group), Modifier.padding(top = 18.dp, bottom = 6.dp))
    if (state.repos.isNotEmpty()) LineField(state.query, gitHub::search, stringResource(R.string.gh_repos_search))
    val visible = state.visibleRepos
    visible.forEachIndexed { index, repo ->
        if (index > 0) RowDivider()
        val chosen = repo.id == state.repo?.id
        LensListRow(
            headline = repo.fullName,
            supporting = listOfNotNull(
                stringResource(if (repo.isPrivate) R.string.gh_private else R.string.gh_public),
                repo.language,
                repo.defaultBranch,
            ).joinToString(" · "),
            leading = { LensTile(R.drawable.ic_branch, tint = if (chosen) LensTheme.colors.accent else LensTheme.colors.text) },
            trailing = { if (chosen) CheckIcon() else RowArrow() },
            modifier = Modifier.selectable(selected = chosen, role = Role.RadioButton) { gitHub.select(repo) },
            horizontalPadding = 0.dp,
        )
    }
    // Lista vazia só é dita quando o GitHub respondeu; falha tem a própria mensagem.
    if (visible.isEmpty() && !state.loading && state.failure == null) {
        LensCaption(
            stringResource(if (state.repos.isEmpty()) R.string.gh_repos_empty else R.string.gh_repos_no_match),
            Modifier.padding(vertical = 10.dp),
        )
    }
    if (state.moreRepos) More(state, gitHub::loadMoreRepositories)
    Status(state)

    val repo = state.repo ?: return
    val commit = state.commit
    LensCaption(stringResource(R.string.gh_selected), Modifier.padding(top = 24.dp, bottom = 10.dp))
    LensCard {
        Text(repo.fullName, style = LensTheme.type.action, color = LensTheme.colors.text)
        Spacer(Modifier.height(6.dp))
        if (commit != null) {
            Text(
                stringResource(R.string.gh_branch_revision, state.branch.orEmpty(), shortRevision(commit)),
                style = LensTheme.type.body,
                color = LensTheme.colors.text,
            )
            Spacer(Modifier.height(10.dp))
        }
        LensChip(label = stringResource(R.string.gh_read_only), icon = R.drawable.ic_lock)
    }
    LensPrimaryButton(
        text = stringResource(R.string.gh_choose_files),
        onClick = gitHub::chooseFiles,
        enabled = commit != null && !state.loading,
        icon = R.drawable.ic_arrow_right,
        modifier = Modifier.padding(top = 18.dp),
    )
}

@Composable
private fun AccountChips(
    state: GitHubLinkState,
    accounts: List<GitHubSourceAccount>,
    onUse: (GitHubSourceAccount) -> Unit,
    onOther: () -> Unit,
) {
    var open by remember { mutableStateOf(false) }
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        LensChip(label = state.account?.login.orEmpty(), icon = R.drawable.ic_user, modifier = Modifier.weight(1f, fill = false))
        Box {
            LensFilterChip(label = stringResource(R.string.gh_change_account), selected = false, onClick = { open = true })
            DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
                accounts.filter { it.id != state.account?.id }.forEach { account ->
                    DropdownMenuItem(text = { Text(account.login) }, onClick = {
                        open = false
                        onUse(account)
                    })
                }
                DropdownMenuItem(
                    text = { Text(stringResource(R.string.gh_other_account)) },
                    onClick = {
                        open = false
                        onOther()
                    },
                )
            }
        }
    }
}

@Composable
private fun Files(gitHub: GitHubLinker, state: GitHubLinkState, projectName: String) {
    val context = LocalContext.current
    LensScreenTitle(text = state.repo?.fullName.orEmpty())
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        BranchChip(state, onSelect = gitHub::selectBranch, onMore = gitHub::loadMoreBranches, modifier = Modifier.weight(1f, fill = false))
        LensChip(label = shortRevision(state.commit.orEmpty()), icon = R.drawable.ic_code)
    }
    val count = state.selected.size
    GroupHeader(
        text = state.location.lastOrNull()?.path?.takeIf { it.isNotEmpty() } ?: stringResource(R.string.gh_files),
        detail = if (count > 0) pluralStringResource(R.plurals.gh_selected_count, count, count) else null,
    )
    if (state.location.size > 1) {
        val parent = state.location[state.location.lastIndex - 1].path.substringAfterLast('/')
        TextButton(onClick = gitHub::back) {
            Text(stringResource(R.string.gh_folder_up, parent.ifEmpty { stringResource(R.string.gh_root) }))
        }
    }
    val root = stringResource(R.string.gh_root)
    state.entries.forEachIndexed { index, entry ->
        if (index > 0) RowDivider()
        val selected = entry.path in state.selected
        val file = entry.kind == GitHubEntry.Kind.File
        LensListRow(
            headline = entry.name,
            supporting = when (entry.kind) {
                GitHubEntry.Kind.Folder -> stringResource(R.string.gh_folder)
                GitHubEntry.Kind.File -> stringResource(
                    R.string.gh_file_detail,
                    entry.path.substringBeforeLast('/', "").replace("/", " / ").ifEmpty { root },
                    Formatter.formatShortFileSize(context, entry.size),
                )
                GitHubEntry.Kind.Protected -> stringResource(R.string.gh_file_protected)
                GitHubEntry.Kind.Other -> stringResource(R.string.gh_file_other)
            },
            leading = {
                LensTile(
                    icon = when {
                        selected -> R.drawable.ic_check
                        entry.kind == GitHubEntry.Kind.Folder -> R.drawable.ic_nav_folder
                        file -> R.drawable.ic_file
                        else -> R.drawable.ic_lock
                    },
                    tint = if (selected) LensTheme.colors.accent else LensTheme.colors.text,
                )
            },
            trailing = if (entry.kind == GitHubEntry.Kind.Folder) ({ RowArrow() }) else null,
            onClick = if (entry.kind == GitHubEntry.Kind.Folder) ({ gitHub.openFolder(entry) }) else null,
            modifier = if (file) {
                Modifier.toggleable(value = selected, role = Role.Checkbox, onValueChange = { gitHub.toggle(entry.path) })
            } else {
                Modifier
            },
            horizontalPadding = 0.dp,
        )
    }
    if (state.entries.isEmpty() && !state.loading && state.failure == null) {
        LensCaption(stringResource(R.string.gh_folder_empty), Modifier.padding(vertical = 10.dp))
    }
    if (state.truncated) LensNote(stringResource(R.string.gh_truncated), Modifier.padding(top = 10.dp), LensTheme.colors.approval)
    Status(state)
    LensNote(stringResource(R.string.gh_pinned), Modifier.padding(top = 16.dp))
    LensPrimaryButton(
        text = stringResource(R.string.gh_link, projectName),
        onClick = gitHub::link,
        enabled = count > 0 && !state.loading,
        icon = R.drawable.ic_check,
        modifier = Modifier.padding(top = 18.dp),
    )
}

@Composable
private fun BranchChip(state: GitHubLinkState, onSelect: (String) -> Unit, onMore: () -> Unit, modifier: Modifier) {
    var open by remember { mutableStateOf(false) }
    val current = state.branch.orEmpty()
    val description = stringResource(R.string.gh_branch_cd, current)
    Box(modifier) {
        LensFilterChip(
            label = current,
            selected = true,
            icon = R.drawable.ic_branch,
            onClick = { open = true },
            modifier = Modifier.semantics { contentDescription = description },
        )
        DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
            state.branches.forEach { name ->
                DropdownMenuItem(
                    text = { Text(name, color = if (name == current) LensTheme.colors.accent else LensTheme.colors.text) },
                    onClick = {
                        open = false
                        if (name != current) onSelect(name)
                    },
                )
            }
            if (state.moreBranches) {
                DropdownMenuItem(text = { Text(stringResource(R.string.gh_more)) }, onClick = onMore, enabled = !state.loading)
            }
        }
    }
}

@Composable
private fun More(state: GitHubLinkState, onMore: () -> Unit) {
    TextButton(onClick = onMore, enabled = !state.loading) { Text(stringResource(R.string.gh_more)) }
}

@Composable
internal fun LineField(value: String, onChange: (String) -> Unit, label: String, secret: Boolean = false) {
    val colors = LensTheme.colors
    OutlinedTextField(
        value = value,
        onValueChange = onChange,
        modifier = Modifier.fillMaxWidth(),
        placeholder = { Text(label, style = LensTheme.type.body, color = colors.textSecondary) },
        textStyle = LensTheme.type.body,
        singleLine = true,
        visualTransformation = if (secret) PasswordVisualTransformation() else VisualTransformation.None,
        keyboardOptions = KeyboardOptions(
            capitalization = KeyboardCapitalization.None,
            autoCorrectEnabled = false,
            keyboardType = if (secret) KeyboardType.Password else KeyboardType.Text,
            imeAction = ImeAction.Done,
        ),
        keyboardActions = KeyboardActions.Default,
        shape = LensTheme.shapes.control,
        colors = OutlinedTextFieldDefaults.colors(
            focusedTextColor = colors.text,
            unfocusedTextColor = colors.text,
            focusedBorderColor = colors.accent,
            unfocusedBorderColor = colors.divider,
            cursorColor = colors.accent,
        ),
    )
}

/** Comparação já mascarada entre a revisão vinculada e a mais nova. */
private class Compared(val update: SourceUpdate, val changes: List<DiffLine>)

/** Revisão nova só entra depois de a pessoa ver o que mudou e aprovar. */
@Composable
internal fun GitHubUpdate(sources: ProjectSources, source: SourceRef, content: String) {
    val scope = rememberCoroutineScope()
    var checking by remember(source.revision) { mutableStateOf(false) }
    var compared by remember(source.revision) { mutableStateOf<Compared?>(null) }
    var notSaved by remember(source.revision) { mutableStateOf(false) }
    Column(Modifier.padding(bottom = 6.dp)) {
        val result = compared
        if (checking) {
            LensCaption(stringResource(R.string.gh_update_checking), Modifier.padding(bottom = 8.dp))
            LensProgress(fraction = null)
        } else if (result?.update !is SourceUpdate.Available) {
            result?.let { LensNote(it.update.text(), Modifier.padding(bottom = 6.dp)) }
            TextButton(
                onClick = {
                    checking = true
                    scope.launch {
                        val update = sources.findUpdate(source)
                        compared = withContext(Dispatchers.Default) { Compared(update, changes(content, update)) }
                        checking = false
                    }
                },
            ) { Text(stringResource(R.string.gh_update_check)) }
        } else {
            val commit = (result.update as SourceUpdate.Available).commit
            if (result.changes.isEmpty()) {
                LensNote(stringResource(R.string.gh_update_same, shortRevision(commit)))
            } else {
                LensCard {
                    LensCaption(stringResource(R.string.gh_update_changes, shortRevision(commit)), Modifier.padding(bottom = 8.dp))
                    DiffLines(result.changes.take(MAX_CHANGES))
                    val hidden = result.changes.size - MAX_CHANGES
                    if (hidden > 0) LensCaption(stringResource(R.string.gh_update_more, hidden), Modifier.padding(top = 8.dp))
                }
            }
            if (notSaved) LensNote(stringResource(R.string.drive_fail_save), Modifier.padding(top = 10.dp), LensTheme.colors.error)
            LensSecondaryButton(
                text = stringResource(R.string.gh_update_apply, shortRevision(commit)),
                onClick = { scope.launch { notSaved = !sources.approveUpdate(source, commit) } },
                modifier = Modifier.padding(vertical = 10.dp),
            )
        }
    }
}

private const val MAX_CHANGES = 120

/** Só as linhas que mudaram. Os dois lados são mascarados antes de comparar. */
private fun changes(content: String, update: SourceUpdate): List<DiffLine> {
    if (update !is SourceUpdate.Available) return emptyList()
    return lineDiff(redactSecretsDetailed(content).text, redactSecretsDetailed(update.text).text).filter { it.kind != DiffKind.Same }
}

@Composable
private fun SourceUpdate.text(): String = when (this) {
    SourceUpdate.Current -> stringResource(R.string.gh_update_none)
    SourceUpdate.BranchGone -> stringResource(R.string.gh_update_branch_gone)
    is SourceUpdate.FileGone -> stringResource(R.string.gh_update_file_gone, shortRevision(commit))
    is SourceUpdate.Failed -> stringResource(stateMessage(state) ?: R.string.source_failed)
    is SourceUpdate.Available -> stringResource(R.string.gh_update_changes, shortRevision(commit))
}

private fun GitHubFailure.message(): Int = when (this) {
    GitHubFailure.NotConfigured -> R.string.gh_fail_not_configured
    GitHubFailure.Expired -> R.string.gh_fail_expired
    GitHubFailure.Denied -> R.string.gh_fail_denied
    GitHubFailure.Rejected -> R.string.gh_fail_rejected
    GitHubFailure.Offline -> R.string.gh_fail_offline
    GitHubFailure.RateLimited -> R.string.gh_fail_rate
    GitHubFailure.NoAccess -> R.string.gh_fail_access
    GitHubFailure.NotFound -> R.string.gh_fail_not_found
    GitHubFailure.Empty -> R.string.gh_fail_empty
    GitHubFailure.OtherRevision -> R.string.gh_fail_other_revision
    GitHubFailure.SaveFailed -> R.string.drive_fail_save
    GitHubFailure.Unexpected -> R.string.gh_fail_unexpected
}
