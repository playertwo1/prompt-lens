package io.github.playertwo1.promptlens.ui.github

import android.content.ClipData
import android.content.ClipboardManager
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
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
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import io.github.playertwo1.promptlens.BuildConfig
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.agent.LoginFlow
import io.github.playertwo1.promptlens.github.GitHubAccountState
import io.github.playertwo1.promptlens.github.GitHubDeviceFlowError
import io.github.playertwo1.promptlens.github.GitHubProjectContext
import io.github.playertwo1.promptlens.github.GitHubRepoSummary
import io.github.playertwo1.promptlens.github.GitHubWorkspaceState

@Composable
fun GitHubOriginBadge(
    context: GitHubProjectContext,
    modifier: Modifier = Modifier,
) {
    Text(
        text = stringResource(R.string.github_origin_label, context.originLabel()),
        style = MaterialTheme.typography.labelMedium,
        color = MaterialTheme.colorScheme.primary,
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
) {
    val context = LocalContext.current
    var tokenInput by remember { mutableStateOf("") }
    var prTitleInput by remember { mutableStateOf("") }
    var prBodyInput by remember { mutableStateOf("") }
    var showPatFallback by remember { mutableStateOf(false) }
    var codeCopied by remember { mutableStateOf(false) }
    var browserErrorRes by remember { mutableStateOf<Int?>(null) }

    val activePrompt = accountState.deviceCodePrompt
    LaunchedEffect(activePrompt?.userCode) {
        codeCopied = false
        browserErrorRes = null
    }

    val canUseDeviceFlow = deviceFlowEnabled && onStartDeviceFlow != null
    val copyCodeLabel = stringResource(R.string.github_device_copy_code)
    val openBrowserAction: (String) -> Boolean = onOpenBrowser ?: { url -> LoginFlow.openBrowser(context, url) }

    Column(
        modifier = modifier
            .fillMaxWidth()
            .padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text(
            text = stringResource(R.string.github_title),
            style = MaterialTheme.typography.titleMedium,
        )

        val account = accountState.account
        if (account == null) {
            if (activePrompt != null) {
                val isSafeVerificationUrl = LoginFlow.isAllowedLoginUrl(activePrompt.verificationUri)
                val copyUserCode = {
                    val clipboard = context.getSystemService(ClipboardManager::class.java)
                    clipboard?.setPrimaryClip(ClipData.newPlainText(copyCodeLabel, activePrompt.userCode))
                    codeCopied = true
                }
                Card(modifier = Modifier.fillMaxWidth()) {
                    Column(
                        modifier = Modifier.padding(12.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Text(
                            text = stringResource(R.string.github_device_code_instructions),
                            style = MaterialTheme.typography.bodySmall,
                        )
                        Text(
                            text = activePrompt.userCode,
                            style = MaterialTheme.typography.headlineSmall.copy(fontFamily = FontFamily.Monospace),
                            modifier = Modifier.clickable(onClick = copyUserCode),
                        )
                        Text(
                            text = stringResource(R.string.github_device_code_waiting),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            OutlinedButton(onClick = copyUserCode) {
                                Text(
                                    stringResource(
                                        if (codeCopied) {
                                            R.string.github_device_code_copied
                                        } else {
                                            R.string.github_device_copy_code
                                        },
                                    ),
                                )
                            }
                            Button(
                                onClick = {
                                    if (!isSafeVerificationUrl) {
                                        browserErrorRes = R.string.github_device_invalid_url
                                    } else {
                                        val opened = openBrowserAction(activePrompt.verificationUri)
                                        browserErrorRes = if (opened) null else R.string.failure_browser
                                    }
                                },
                                enabled = isSafeVerificationUrl,
                            ) {
                                Text(stringResource(R.string.github_device_open_browser))
                            }
                        }
                        TextButton(onClick = onCancelDeviceFlow) {
                            Text(stringResource(R.string.github_device_cancel))
                        }
                    }
                }
            } else if (canUseDeviceFlow) {
                Button(
                    onClick = { onStartDeviceFlow?.invoke() },
                    enabled = !accountState.isConnecting,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Text(stringResource(R.string.github_sign_in_browser))
                }
                TextButton(onClick = { showPatFallback = !showPatFallback }) {
                    Text(stringResource(R.string.github_use_pat_fallback))
                }
                if (showPatFallback) {
                    OutlinedTextField(
                        value = tokenInput,
                        onValueChange = { tokenInput = it },
                        label = { Text(stringResource(R.string.github_connect_pat)) },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                    )
                    OutlinedButton(
                        onClick = { onConnectToken(tokenInput) },
                        enabled = tokenInput.isNotBlank() && !accountState.isConnecting,
                    ) {
                        Text(stringResource(R.string.github_connect_pat))
                    }
                }
            } else {
                OutlinedTextField(
                    value = tokenInput,
                    onValueChange = { tokenInput = it },
                    label = { Text(stringResource(R.string.github_connect_pat)) },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                Button(
                    onClick = { onConnectToken(tokenInput) },
                    enabled = tokenInput.isNotBlank() && !accountState.isConnecting,
                ) {
                    Text(stringResource(R.string.github_connect_pat))
                }
            }
        } else {
            Card(modifier = Modifier.fillMaxWidth()) {
                Column(
                    modifier = Modifier.padding(12.dp),
                    verticalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Text(
                        text = stringResource(R.string.github_account_label, account.login),
                        style = MaterialTheme.typography.bodyMedium,
                    )
                    Text(
                        text = stringResource(
                            R.string.github_scopes_label,
                            account.scopes.ifEmpty { accountState.requiredScopes }.joinToString(", "),
                        ),
                        style = MaterialTheme.typography.bodySmall,
                    )
                    OutlinedButton(onClick = onDisconnect) {
                        Text(stringResource(R.string.github_disconnect))
                    }
                }
            }

            accountState.authorizedRepos.forEach { repo ->
                OutlinedButton(
                    onClick = { onSelectRepo(repo) },
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Text("${repo.fullName} (${repo.defaultBranch})")
                }
            }
        }

        workspaceState.activeContext?.let { ctx ->
            GitHubOriginBadge(context = ctx)
        }

        workspaceState.pendingProposal?.let { proposal ->
            Card(modifier = Modifier.fillMaxWidth()) {
                Column(
                    modifier = Modifier.padding(12.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Text(
                        text = stringResource(R.string.github_proposal_title),
                        style = MaterialTheme.typography.titleSmall,
                    )
                    Text(
                        text = "${proposal.owner}/${proposal.repo} · ${proposal.workingBranch} <- ${proposal.baseBranch}",
                        style = MaterialTheme.typography.bodySmall,
                    )
                    Text(
                        text = proposal.commitMessage,
                        style = MaterialTheme.typography.bodyMedium,
                    )
                    OutlinedTextField(
                        value = prTitleInput,
                        onValueChange = { prTitleInput = it },
                        label = { Text(stringResource(R.string.github_pr_create_title)) },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                    )
                    OutlinedTextField(
                        value = prBodyInput,
                        onValueChange = { prBodyInput = it },
                        label = { Text("PR body") },
                        modifier = Modifier.fillMaxWidth(),
                    )
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Button(
                            onClick = {
                                onApproveAndPublish(
                                    proposal.pushApprovalBindingHash,
                                    prTitleInput.takeIf { it.isNotBlank() },
                                    prBodyInput.takeIf { it.isNotBlank() },
                                    proposal.baseBranch,
                                )
                            },
                        ) {
                            Text(stringResource(R.string.github_proposal_approve_push))
                        }
                        OutlinedButton(onClick = onCancelProposal) {
                            Text(stringResource(R.string.github_proposal_cancel))
                        }
                    }
                }
            }
        }

        workspaceState.publishResult?.let { result ->
            val pr = result.pullRequest
            if (pr != null) {
                Text(
                    text = stringResource(R.string.github_pr_confirmed, pr.number, pr.htmlUrl),
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.primary,
                )
            } else {
                Text(
                    text = "Commit ${result.commitSha.take(7)} (${result.workingBranch})",
                    style = MaterialTheme.typography.bodyMedium,
                )
            }
        }

        val accountError = when (accountState.deviceFlowError) {
            GitHubDeviceFlowError.EXPIRED -> stringResource(R.string.github_device_expired)
            GitHubDeviceFlowError.DENIED -> stringResource(R.string.github_device_denied)
            null -> accountState.lastError
        }
        val error = workspaceState.lastError ?: browserErrorRes?.let { stringResource(it) } ?: accountError
        if (error != null) {
            Text(
                text = error,
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.error,
            )
        }
    }
}
