package io.github.playertwo1.promptlens.ui.github

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import io.github.playertwo1.promptlens.BuildConfig
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.agent.LoginFlow
import io.github.playertwo1.promptlens.github.GitHubAccountState
import io.github.playertwo1.promptlens.github.GitHubAuthLinks
import io.github.playertwo1.promptlens.github.GitHubDeviceFlowError
import io.github.playertwo1.promptlens.github.GitHubProjectContext
import io.github.playertwo1.promptlens.github.GitHubRepoSummary
import io.github.playertwo1.promptlens.github.GitHubWorkspaceState
import io.github.playertwo1.promptlens.ui.components.GitHubDeviceCodeCard
import io.github.playertwo1.promptlens.ui.components.LensCaption
import io.github.playertwo1.promptlens.ui.components.LensCard
import io.github.playertwo1.promptlens.ui.components.LensEmptyState
import io.github.playertwo1.promptlens.ui.components.LensListRow
import io.github.playertwo1.promptlens.ui.components.LensNote
import io.github.playertwo1.promptlens.ui.components.LensPrimaryButton
import io.github.playertwo1.promptlens.ui.components.LensProgress
import io.github.playertwo1.promptlens.ui.components.LensSecondaryButton
import io.github.playertwo1.promptlens.ui.components.LensSectionTitle
import io.github.playertwo1.promptlens.ui.components.LensTile
import io.github.playertwo1.promptlens.ui.components.LineField
import io.github.playertwo1.promptlens.ui.theme.LensTheme

@Composable
fun GitHubOriginBadge(
    context: GitHubProjectContext,
    modifier: Modifier = Modifier,
) {
    LensCaption(
        text = stringResource(R.string.github_origin_label, context.originLabel()),
        color = LensTheme.colors.accent,
        modifier = modifier,
    )
}

@Composable
fun GitHubPanel(
    accountState: GitHubAccountState,
    workspaceState: GitHubWorkspaceState,
    onConnectToken: (String) -> Unit,
    onDisconnect: () -> Unit,
    onSelectRepo: (GitHubRepoSummary) -> Unit,
    onApproveAndPublish: (pushHash: String, prTitle: String?, prBody: String?, prBase: String?) -> Unit,
    onCancelProposal: () -> Unit,
    modifier: Modifier = Modifier,
    deviceFlowEnabled: Boolean = BuildConfig.GITHUB_OAUTH_CLIENT_ID.isNotBlank(),
    onStartDeviceFlow: (() -> Unit)? = null,
    onCancelDeviceFlow: () -> Unit = onDisconnect,
    onOpenBrowser: ((String) -> Boolean)? = null,
    onRefreshRepos: (() -> Unit)? = null,
    customOAuthClientId: String = "",
    onSaveOAuthClientId: ((String) -> Boolean)? = null,
    onClearOAuthClientId: (() -> Unit)? = null,
) {
    val colors = LensTheme.colors
    var tokenInput by remember { mutableStateOf("") }
    var prTitleInput by rememberSaveable { mutableStateOf("") }
    var prBodyInput by rememberSaveable { mutableStateOf("") }
    var showPatFallback by rememberSaveable { mutableStateOf(false) }
    var showDisconnectDialog by remember { mutableStateOf(false) }
    var lastProposalHash by rememberSaveable { mutableStateOf(workspaceState.pendingProposal?.pushApprovalBindingHash) }

    val activePrompt = accountState.deviceCodePrompt
    val isBusy = accountState.isConnecting || accountState.isRefreshingRepos || workspaceState.isLoading

    LaunchedEffect(workspaceState.pendingProposal?.pushApprovalBindingHash) {
        val currentHash = workspaceState.pendingProposal?.pushApprovalBindingHash
        if (currentHash != lastProposalHash) {
            lastProposalHash = currentHash
            prTitleInput = ""
            prBodyInput = ""
        }
    }

    LaunchedEffect(accountState.account?.login) {
        if (accountState.account == null) {
            showDisconnectDialog = false
        }
    }

    val canUseDeviceFlow = deviceFlowEnabled && onStartDeviceFlow != null

    Column(
        modifier = modifier.fillMaxWidth(),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        if (isBusy) {
            LensProgress(fraction = null)
        }

        val account = accountState.account
        if (account == null) {
            if (activePrompt != null) {
                GitHubDeviceCodeCard(
                    prompt = activePrompt,
                    onCancel = onCancelDeviceFlow,
                    onOpenBrowser = onOpenBrowser,
                )
            } else if (canUseDeviceFlow) {
                LensPrimaryButton(
                    text = stringResource(R.string.github_sign_in_browser),
                    onClick = { onStartDeviceFlow?.invoke() },
                    enabled = !isBusy,
                )
                TextButton(
                    onClick = { showPatFallback = !showPatFallback },
                    enabled = !isBusy,
                ) {
                    Text(
                        text = stringResource(R.string.github_use_pat_fallback),
                        color = colors.accent,
                    )
                }
                if (showPatFallback) {
                    PatTokenInput(
                        tokenInput = tokenInput,
                        onTokenChange = { tokenInput = it },
                        enabled = !isBusy,
                        primarySubmit = false,
                        onSubmit = {
                            val submitted = tokenInput
                            tokenInput = ""
                            onConnectToken(submitted)
                        },
                    )
                }
            } else {
                PatTokenInput(
                    tokenInput = tokenInput,
                    onTokenChange = { tokenInput = it },
                    enabled = !isBusy,
                    primarySubmit = true,
                    onSubmit = {
                        val submitted = tokenInput
                        tokenInput = ""
                        onConnectToken(submitted)
                    },
                )
            }
            if (activePrompt == null) {
                GitHubAuthGuideSection(
                    customOAuthClientId = customOAuthClientId,
                    hasBuildDefaultClientId = BuildConfig.GITHUB_OAUTH_CLIENT_ID.isNotBlank(),
                    enabled = !isBusy,
                    onOpenBrowser = onOpenBrowser,
                    onSaveOAuthClientId = onSaveOAuthClientId,
                    onClearOAuthClientId = onClearOAuthClientId,
                )
            }
        } else {
            LensCard {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(
                        text = stringResource(R.string.github_account_label, account.login),
                        style = LensTheme.type.action,
                        color = colors.text,
                    )
                    LensCaption(
                        text = stringResource(
                            R.string.github_scopes_label,
                            account.scopes.ifEmpty { accountState.requiredScopes }.joinToString(", "),
                        ),
                    )
                    LensSecondaryButton(
                        text = stringResource(R.string.github_disconnect),
                        onClick = { showDisconnectDialog = true },
                        enabled = !isBusy,
                    )
                }
            }

            LensSectionTitle(
                text = stringResource(R.string.github_repos_section_title),
                action = if (onRefreshRepos != null && accountState.authorizedRepos.isNotEmpty()) {
                    {
                        TextButton(
                            onClick = onRefreshRepos,
                            enabled = !isBusy,
                        ) {
                            Text(
                                text = stringResource(R.string.github_repos_refresh),
                                color = if (isBusy) colors.textSecondary else colors.accent,
                            )
                        }
                    }
                } else {
                    null
                },
            )
            if (accountState.authorizedRepos.isEmpty()) {
                LensEmptyState(
                    icon = R.drawable.ic_branch,
                    title = stringResource(R.string.github_repos_empty_title),
                    body = stringResource(R.string.github_repos_empty_body),
                )
                if (onRefreshRepos != null) {
                    LensSecondaryButton(
                        text = stringResource(R.string.github_repos_refresh),
                        onClick = onRefreshRepos,
                        enabled = !isBusy,
                    )
                }
            } else {
                accountState.authorizedRepos.forEach { repo ->
                    val isSelected = workspaceState.selectedRepo?.id == repo.id ||
                        workspaceState.activeContext?.let {
                            it.owner == repo.owner && it.repo == repo.name
                        } == true
                    LensListRow(
                        headline = repo.fullName,
                        supporting = repo.defaultBranch,
                        leading = {
                            LensTile(
                                icon = R.drawable.ic_branch,
                                tint = if (isSelected) colors.accent else colors.text,
                            )
                        },
                        trailing = if (isSelected) {
                            {
                                Icon(
                                    painter = painterResource(R.drawable.ic_check),
                                    contentDescription = stringResource(R.string.github_repo_selected_cd),
                                    tint = colors.success,
                                )
                            }
                        } else {
                            null
                        },
                        onClick = if (isBusy) {
                            null
                        } else {
                            { onSelectRepo(repo) }
                        },
                        horizontalPadding = 0.dp,
                        modifier = Modifier.semantics { selected = isSelected },
                    )
                }
            }

            if (showDisconnectDialog) {
                AlertDialog(
                    onDismissRequest = { showDisconnectDialog = false },
                    title = {
                        Text(
                            text = stringResource(R.string.github_disconnect_title, account.login),
                            style = LensTheme.type.action,
                            color = colors.text,
                        )
                    },
                    text = {
                        Text(
                            text = stringResource(R.string.github_disconnect_body),
                            style = LensTheme.type.body,
                            color = colors.textSecondary,
                        )
                    },
                    confirmButton = {
                        TextButton(
                            onClick = {
                                showDisconnectDialog = false
                                onDisconnect()
                            },
                        ) {
                            Text(
                                text = stringResource(R.string.github_disconnect_confirm),
                                color = colors.error,
                            )
                        }
                    },
                    dismissButton = {
                        TextButton(onClick = { showDisconnectDialog = false }) {
                            Text(
                                text = stringResource(R.string.action_cancel),
                                color = colors.textSecondary,
                            )
                        }
                    },
                )
            }
        }

        workspaceState.activeContext?.let { ctx ->
            GitHubOriginBadge(context = ctx)
        }

        workspaceState.pendingProposal?.let { proposal ->
            LensCard {
                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    Text(
                        text = stringResource(R.string.github_proposal_title),
                        style = LensTheme.type.action,
                        color = colors.text,
                    )
                    LensCaption(
                        text = "${proposal.owner}/${proposal.repo} · ${proposal.workingBranch} <- ${proposal.baseBranch}",
                    )
                    Text(
                        text = proposal.commitMessage,
                        style = LensTheme.type.body,
                        color = colors.text,
                    )
                    OutlinedTextField(
                        value = prTitleInput,
                        onValueChange = { prTitleInput = it },
                        label = { Text(stringResource(R.string.github_pr_create_title)) },
                        singleLine = true,
                        enabled = !isBusy,
                        modifier = Modifier.fillMaxWidth(),
                    )
                    OutlinedTextField(
                        value = prBodyInput,
                        onValueChange = { prBodyInput = it },
                        label = { Text(stringResource(R.string.github_pr_body_label)) },
                        enabled = !isBusy,
                        modifier = Modifier.fillMaxWidth(),
                    )
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        LensPrimaryButton(
                            text = stringResource(R.string.github_proposal_approve_push),
                            onClick = {
                                onApproveAndPublish(
                                    proposal.pushApprovalBindingHash,
                                    prTitleInput.takeIf { it.isNotBlank() },
                                    prBodyInput.takeIf { it.isNotBlank() },
                                    proposal.baseBranch,
                                )
                            },
                            enabled = !isBusy,
                            fillMaxWidth = false,
                            modifier = Modifier.weight(1f),
                        )
                        LensSecondaryButton(
                            text = stringResource(R.string.github_proposal_cancel),
                            onClick = onCancelProposal,
                            enabled = !isBusy,
                            fillMaxWidth = false,
                            modifier = Modifier.weight(1f),
                        )
                    }
                }
            }
        }

        workspaceState.publishResult?.let { result ->
            val pr = result.pullRequest
            val confirmationText = if (pr != null) {
                stringResource(R.string.github_pr_confirmed, pr.number, pr.htmlUrl)
            } else {
                stringResource(R.string.github_commit_confirmed, result.commitSha.take(7), result.workingBranch)
            }
            LensNote(
                text = confirmationText,
                borderColor = colors.success,
            )
        }

        val accountError = when (accountState.deviceFlowError) {
            GitHubDeviceFlowError.EXPIRED -> stringResource(R.string.github_device_expired)
            GitHubDeviceFlowError.DENIED -> stringResource(R.string.github_device_denied)
            null -> accountState.lastError
        }
        val error = workspaceState.lastError ?: accountError
        if (error != null) {
            LensNote(
                text = error,
                borderColor = colors.error,
            )
        }
    }
}

@Composable
private fun PatTokenInput(
    tokenInput: String,
    onTokenChange: (String) -> Unit,
    enabled: Boolean,
    primarySubmit: Boolean,
    onSubmit: () -> Unit,
) {
    val canSubmit = tokenInput.isNotBlank() && enabled
    val submit = {
        if (canSubmit) {
            onSubmit()
        }
    }
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        LineField(
            value = tokenInput,
            onChange = onTokenChange,
            label = stringResource(R.string.github_connect_pat),
            secret = true,
            enabled = enabled,
            onDone = submit,
        )
        if (primarySubmit) {
            LensPrimaryButton(
                text = stringResource(R.string.github_connect_pat),
                onClick = submit,
                enabled = canSubmit,
            )
        } else {
            LensSecondaryButton(
                text = stringResource(R.string.github_connect_pat),
                onClick = submit,
                enabled = canSubmit,
            )
        }
    }
}

@Composable
internal fun GitHubAuthGuideSection(
    customOAuthClientId: String,
    hasBuildDefaultClientId: Boolean,
    enabled: Boolean,
    onOpenBrowser: ((String) -> Boolean)?,
    onSaveOAuthClientId: ((String) -> Boolean)?,
    onClearOAuthClientId: (() -> Unit)?,
) {
    val context = LocalContext.current
    val colors = LensTheme.colors
    var expanded by rememberSaveable { mutableStateOf(false) }
    var linkErrorRes by remember { mutableStateOf<Int?>(null) }
    val actionLabel = stringResource(
        if (expanded) R.string.github_guide_hide else R.string.github_guide_show,
    )
    val expandedStateLabel = stringResource(
        if (expanded) R.string.state_expanded else R.string.state_collapsed,
    )
    val openValidatedLink: (String) -> Unit = { url ->
        if (!LoginFlow.isAllowedLoginUrl(url)) {
            linkErrorRes = R.string.github_guide_link_invalid
        } else {
            val opener = onOpenBrowser ?: { target -> LoginFlow.openBrowser(context, target) }
            linkErrorRes = if (opener(url)) null else R.string.failure_browser
        }
    }

    LensCard {
        Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .defaultMinSize(minHeight = 48.dp)
                    .clickable(role = Role.Button, onClickLabel = actionLabel) { expanded = !expanded }
                    .semantics {
                        stateDescription = expandedStateLabel
                    },
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Text(
                    text = stringResource(R.string.github_guide_title),
                    style = LensTheme.type.action,
                    color = colors.text,
                    modifier = Modifier
                        .weight(1f)
                        .semantics { heading() },
                )
                Text(
                    text = actionLabel,
                    style = LensTheme.type.action,
                    color = colors.accent,
                )
            }
            AnimatedVisibility(visible = expanded) {
                Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    GuideStepBlock(
                        title = stringResource(R.string.github_guide_pat_title),
                        steps = stringResource(R.string.github_guide_pat_steps),
                        linkLabel = stringResource(R.string.github_guide_pat_link),
                        url = GitHubAuthLinks.FINE_GRAINED_PAT_URL,
                        enabled = enabled,
                        onOpenLink = openValidatedLink,
                    )
                    GuideStepBlock(
                        title = stringResource(R.string.github_guide_oauth_title),
                        steps = stringResource(R.string.github_guide_oauth_steps),
                        linkLabel = stringResource(R.string.github_guide_oauth_link),
                        url = GitHubAuthLinks.OAUTH_APP_URL,
                        enabled = enabled,
                        onOpenLink = openValidatedLink,
                    )
                    if (linkErrorRes != null) {
                        LensNote(
                            text = stringResource(linkErrorRes ?: R.string.failure_browser),
                            borderColor = colors.error,
                        )
                    }
                    if (onSaveOAuthClientId != null) {
                        OAuthClientIdEditor(
                            savedClientId = customOAuthClientId,
                            hasBuildDefaultClientId = hasBuildDefaultClientId,
                            enabled = enabled,
                            onSave = onSaveOAuthClientId,
                            onClear = onClearOAuthClientId,
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun GuideStepBlock(
    title: String,
    steps: String,
    linkLabel: String,
    url: String,
    enabled: Boolean,
    onOpenLink: (String) -> Unit,
) {
    val colors = LensTheme.colors
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Text(
            text = title,
            style = LensTheme.type.action,
            color = colors.text,
            modifier = Modifier.semantics { heading() },
        )
        Text(
            text = steps,
            style = LensTheme.type.body,
            color = colors.textSecondary,
        )
        LensSecondaryButton(
            text = linkLabel,
            onClick = { onOpenLink(url) },
            enabled = enabled,
        )
        LensCaption(text = url)
    }
}

@Composable
private fun OAuthClientIdEditor(
    savedClientId: String,
    hasBuildDefaultClientId: Boolean,
    enabled: Boolean,
    onSave: (String) -> Boolean,
    onClear: (() -> Unit)?,
) {
    val colors = LensTheme.colors
    var draft by remember(savedClientId) { mutableStateOf(savedClientId) }
    var feedbackRes by remember { mutableStateOf<Int?>(null) }
    var isError by remember { mutableStateOf(false) }
    val trimmedDraft = draft.trim()
    val canSave = enabled && trimmedDraft != savedClientId
    val submitSave = {
        if (canSave) {
            val saved = onSave(draft)
            if (saved) {
                isError = false
                feedbackRes = if (trimmedDraft.isEmpty()) {
                    R.string.github_client_id_cleared
                } else {
                    R.string.github_client_id_saved
                }
            } else {
                isError = true
                feedbackRes = R.string.github_client_id_invalid
            }
        }
    }

    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        OutlinedTextField(
            value = draft,
            onValueChange = {
                draft = it
                isError = false
                feedbackRes = null
            },
            label = { Text(stringResource(R.string.github_client_id_label)) },
            singleLine = true,
            enabled = enabled,
            isError = isError,
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
            keyboardActions = KeyboardActions(onDone = { submitSave() }),
            modifier = Modifier.fillMaxWidth(),
        )
        LensCaption(
            text = when {
                savedClientId.isNotEmpty() -> stringResource(R.string.github_client_id_active_custom)
                hasBuildDefaultClientId -> stringResource(R.string.github_client_id_active_default)
                else -> stringResource(R.string.github_client_id_hint)
            },
        )
        if (feedbackRes != null) {
            LensNote(
                text = stringResource(feedbackRes ?: R.string.github_client_id_saved),
                borderColor = if (isError) colors.error else colors.success,
            )
        }
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            LensPrimaryButton(
                text = stringResource(R.string.github_client_id_save),
                onClick = submitSave,
                enabled = canSave,
                fillMaxWidth = false,
                modifier = Modifier.weight(1f),
            )
            if (onClear != null && (savedClientId.isNotEmpty() || draft.isNotEmpty())) {
                LensSecondaryButton(
                    text = stringResource(R.string.github_client_id_clear),
                    onClick = {
                        draft = ""
                        onClear()
                        isError = false
                        feedbackRes = R.string.github_client_id_cleared
                    },
                    enabled = enabled,
                    fillMaxWidth = false,
                    modifier = Modifier.weight(1f),
                )
            }
        }
    }
}
