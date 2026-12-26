package io.github.playertwo1.promptlens.ui.github

import android.content.ClipData
import android.content.ClipboardManager
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import io.github.playertwo1.promptlens.BuildConfig
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.agent.LoginFlow
import io.github.playertwo1.promptlens.github.GitHubAccountState
import io.github.playertwo1.promptlens.github.GitHubDeviceFlowError
import io.github.playertwo1.promptlens.github.GitHubProjectContext
import io.github.playertwo1.promptlens.github.GitHubRepoSummary
import io.github.playertwo1.promptlens.github.GitHubWorkspaceState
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
) {
    val context = LocalContext.current
    val colors = LensTheme.colors
    var tokenInput by remember { mutableStateOf("") }
    var tokenVisible by remember { mutableStateOf(false) }
    var prTitleInput by remember { mutableStateOf("") }
    var prBodyInput by remember { mutableStateOf("") }
    var showPatFallback by remember { mutableStateOf(false) }
    var showDisconnectDialog by remember { mutableStateOf(false) }
    var codeCopied by remember { mutableStateOf(false) }
    var browserErrorRes by remember { mutableStateOf<Int?>(null) }

    val activePrompt = accountState.deviceCodePrompt
    val isBusy = accountState.isConnecting || accountState.isRefreshingRepos || workspaceState.isLoading

    LaunchedEffect(activePrompt?.userCode) {
        codeCopied = false
        browserErrorRes = null
    }

    LaunchedEffect(workspaceState.pendingProposal?.pushApprovalBindingHash) {
        prTitleInput = ""
        prBodyInput = ""
    }

    LaunchedEffect(accountState.account?.login) {
        if (accountState.account == null) {
            showDisconnectDialog = false
        }
    }

    val canUseDeviceFlow = deviceFlowEnabled && onStartDeviceFlow != null
    val copyCodeLabel = stringResource(R.string.github_device_copy_code)
    val openBrowserAction: (String) -> Boolean = onOpenBrowser ?: { url -> LoginFlow.openBrowser(context, url) }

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
                val isSafeVerificationUrl = LoginFlow.isAllowedLoginUrl(activePrompt.verificationUri)
                val copyUserCode = {
                    val clipboard = context.getSystemService(ClipboardManager::class.java)
                    clipboard?.setPrimaryClip(ClipData.newPlainText(copyCodeLabel, activePrompt.userCode))
                    codeCopied = true
                }
                LensCard {
                    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                        Text(
                            text = stringResource(R.string.github_device_code_instructions),
                            style = LensTheme.type.body,
                            color = colors.text,
                        )
                        Text(
                            text = activePrompt.userCode,
                            style = LensTheme.type.title.copy(fontFamily = FontFamily.Monospace),
                            color = colors.text,
                            modifier = Modifier.clickable(onClick = copyUserCode),
                        )
                        LensCaption(
                            text = stringResource(R.string.github_device_url_label, activePrompt.verificationUri),
                        )
                        LensCaption(
                            text = stringResource(R.string.github_device_code_waiting),
                        )
                        if (!isSafeVerificationUrl) {
                            LensNote(
                                text = stringResource(R.string.github_device_invalid_url),
                                borderColor = colors.error,
                            )
                        }
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            LensSecondaryButton(
                                text = stringResource(
                                    if (codeCopied) {
                                        R.string.github_device_code_copied
                                    } else {
                                        R.string.github_device_copy_code
                                    },
                                ),
                                onClick = copyUserCode,
                                fillMaxWidth = false,
                                modifier = Modifier.weight(1f),
                            )
                            LensPrimaryButton(
                                text = stringResource(R.string.github_device_open_browser),
                                onClick = {
                                    if (!isSafeVerificationUrl) {
                                        browserErrorRes = R.string.github_device_invalid_url
                                    } else {
                                        val opened = openBrowserAction(activePrompt.verificationUri)
                                        browserErrorRes = if (opened) null else R.string.failure_browser
                                    }
                                },
                                // isConnecting stays true while waiting for the authorization made in the browser.
                                enabled = isSafeVerificationUrl,
                                fillMaxWidth = false,
                                modifier = Modifier.weight(1f),
                            )
                        }
                        TextButton(onClick = onCancelDeviceFlow) {
                            Text(
                                text = stringResource(R.string.github_device_cancel),
                                color = colors.textSecondary,
                            )
                        }
                    }
                }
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
                        tokenVisible = tokenVisible,
                        onToggleVisibility = { tokenVisible = !tokenVisible },
                        enabled = !isBusy,
                        primarySubmit = false,
                        onSubmit = {
                            val submitted = tokenInput
                            tokenInput = ""
                            tokenVisible = false
                            onConnectToken(submitted)
                        },
                    )
                }
            } else {
                PatTokenInput(
                    tokenInput = tokenInput,
                    onTokenChange = { tokenInput = it },
                    tokenVisible = tokenVisible,
                    onToggleVisibility = { tokenVisible = !tokenVisible },
                    enabled = !isBusy,
                    primarySubmit = true,
                    onSubmit = {
                        val submitted = tokenInput
                        tokenInput = ""
                        tokenVisible = false
                        onConnectToken(submitted)
                    },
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
        val error = workspaceState.lastError ?: browserErrorRes?.let { stringResource(it) } ?: accountError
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
    tokenVisible: Boolean,
    onToggleVisibility: () -> Unit,
    enabled: Boolean,
    primarySubmit: Boolean,
    onSubmit: () -> Unit,
) {
    val colors = LensTheme.colors
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        OutlinedTextField(
            value = tokenInput,
            onValueChange = onTokenChange,
            label = { Text(stringResource(R.string.github_connect_pat)) },
            singleLine = true,
            enabled = enabled,
            visualTransformation = if (tokenVisible) VisualTransformation.None else PasswordVisualTransformation(),
            keyboardOptions = KeyboardOptions(
                keyboardType = KeyboardType.Password,
                autoCorrectEnabled = false,
            ),
            trailingIcon = {
                IconButton(onClick = onToggleVisibility, enabled = enabled) {
                    Icon(
                        painter = painterResource(R.drawable.ic_eye),
                        contentDescription = stringResource(
                            if (tokenVisible) R.string.github_token_hide_cd else R.string.github_token_show_cd,
                        ),
                        tint = if (tokenVisible) colors.accent else colors.textSecondary,
                    )
                }
            },
            modifier = Modifier.fillMaxWidth(),
        )
        if (primarySubmit) {
            LensPrimaryButton(
                text = stringResource(R.string.github_connect_pat),
                onClick = onSubmit,
                enabled = tokenInput.isNotBlank() && enabled,
            )
        } else {
            LensSecondaryButton(
                text = stringResource(R.string.github_connect_pat),
                onClick = onSubmit,
                enabled = tokenInput.isNotBlank() && enabled,
            )
        }
    }
}
