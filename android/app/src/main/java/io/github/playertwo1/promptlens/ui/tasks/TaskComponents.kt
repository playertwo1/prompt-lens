package io.github.playertwo1.promptlens.ui.tasks

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.project.ProjectChangeset
import io.github.playertwo1.promptlens.tasks.TaskExecutionSnapshot
import io.github.playertwo1.promptlens.tasks.TaskState
import io.github.playertwo1.promptlens.ui.components.LensCard

@Composable
fun TaskApprovalCard(
    snapshot: TaskExecutionSnapshot,
    onApproveOnce: () -> Unit,
    onDeny: () -> Unit,
    onCancel: () -> Unit,
    onProposeChangeset: ((ProjectChangeset) -> Unit)? = null,
    modifier: Modifier = Modifier,
) {
    var collapsed by rememberSaveable(snapshot.spec.id) { mutableStateOf(false) }
    var showFullscreenReview by rememberSaveable(snapshot.spec.id) { mutableStateOf(false) }

    LensCard(modifier = modifier.fillMaxWidth()) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(12.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Text(
                    text = stringResource(R.string.task_approval_title),
                    style = MaterialTheme.typography.titleSmall,
                )
                TextButton(onClick = { collapsed = !collapsed }) {
                    Text(
                        text = stringResource(
                            if (collapsed) R.string.task_expand else R.string.task_collapse,
                        ),
                    )
                }
            }

            Text(
                text = statusLabel(snapshot.state),
                style = MaterialTheme.typography.labelMedium,
                color = MaterialTheme.colorScheme.primary,
            )

            if (!collapsed) {
                Text(
                    text = stringResource(R.string.task_approval_tool, snapshot.spec.allowedTool),
                    style = MaterialTheme.typography.bodySmall,
                )
                val filesText = if (snapshot.spec.inputs.isEmpty()) {
                    "-"
                } else {
                    snapshot.spec.inputs.joinToString(", ")
                }
                Text(
                    text = stringResource(R.string.task_approval_files, filesText),
                    style = MaterialTheme.typography.bodySmall,
                )
                Text(
                    text = stringResource(R.string.task_approval_action),
                    style = MaterialTheme.typography.bodySmall,
                )

                if (snapshot.state == TaskState.Running || snapshot.state == TaskState.Cancelling) {
                    LinearProgressIndicator(
                        progress = { snapshot.progress },
                        modifier = Modifier.fillMaxWidth(),
                    )
                }

                if (snapshot.sanitizedOutput.isNotBlank()) {
                    Text(
                        text = snapshot.sanitizedOutput,
                        style = MaterialTheme.typography.bodySmall,
                    )
                }

                if (snapshot.failureReason != null && snapshot.sanitizedOutput.isBlank()) {
                    Text(
                        text = snapshot.failureReason,
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.error,
                    )
                }

                when (snapshot.state) {
                    TaskState.AwaitingApproval -> {
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            Button(onClick = onApproveOnce) {
                                Text(text = stringResource(R.string.task_approve_once))
                            }
                            OutlinedButton(onClick = onDeny) {
                                Text(text = stringResource(R.string.task_deny))
                            }
                        }
                        TextButton(onClick = { showFullscreenReview = true }) {
                            Text(text = stringResource(R.string.task_review_fullscreen))
                        }
                    }

                    TaskState.Running -> {
                        OutlinedButton(onClick = onCancel) {
                            Text(text = stringResource(R.string.task_cancel))
                        }
                    }

                    TaskState.Succeeded -> {
                        val changeset = snapshot.proposedChangeset
                        if (changeset != null && onProposeChangeset != null) {
                            Button(onClick = { onProposeChangeset(changeset) }) {
                                Text(
                                    text = stringResource(
                                        R.string.task_propose_changeset,
                                        changeset.changes.size,
                                    ),
                                )
                            }
                        }
                    }

                    else -> Unit
                }
            }
        }
    }

    if (showFullscreenReview) {
        TaskFullscreenReviewDialog(
            snapshot = snapshot,
            onApproveOnce = {
                showFullscreenReview = false
                onApproveOnce()
            },
            onDeny = {
                showFullscreenReview = false
                onDeny()
            },
            onDismiss = { showFullscreenReview = false },
        )
    }
}

@Composable
fun TaskFullscreenReviewDialog(
    snapshot: TaskExecutionSnapshot,
    onApproveOnce: () -> Unit,
    onDeny: () -> Unit,
    onDismiss: () -> Unit,
) {
    Dialog(
        onDismissRequest = onDismiss,
        properties = DialogProperties(usePlatformDefaultWidth = false),
    ) {
        Surface(
            modifier = Modifier
                .fillMaxWidth()
                .padding(16.dp),
            shape = MaterialTheme.shapes.medium,
        ) {
            Column(
                modifier = Modifier
                    .verticalScroll(rememberScrollState())
                    .padding(16.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Text(
                    text = stringResource(R.string.task_approval_title),
                    style = MaterialTheme.typography.titleMedium,
                )
                Text(
                    text = stringResource(R.string.task_approval_tool, snapshot.spec.allowedTool),
                    style = MaterialTheme.typography.bodyMedium,
                )
                Text(
                    text = stringResource(
                        R.string.task_approval_files,
                        snapshot.spec.inputs.joinToString(", ").ifBlank { "-" },
                    ),
                    style = MaterialTheme.typography.bodyMedium,
                )
                Text(
                    text = stringResource(R.string.task_approval_action),
                    style = MaterialTheme.typography.bodyMedium,
                )
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Button(onClick = onApproveOnce) {
                        Text(text = stringResource(R.string.task_approve_once))
                    }
                    OutlinedButton(onClick = onDeny) {
                        Text(text = stringResource(R.string.task_deny))
                    }
                }
            }
        }
    }
}

@Composable
private fun statusLabel(state: TaskState): String = when (state) {
    TaskState.AwaitingApproval -> stringResource(R.string.task_status_awaiting)
    TaskState.Running -> stringResource(R.string.task_status_running)
    TaskState.Cancelling -> stringResource(R.string.task_status_cancelling)
    TaskState.Succeeded -> stringResource(R.string.task_status_succeeded)
    TaskState.Failed -> stringResource(R.string.task_status_failed)
    TaskState.Cancelled -> stringResource(R.string.task_status_cancelled)
    TaskState.Denied -> stringResource(R.string.task_status_denied)
    TaskState.IncompatibleRuntime -> stringResource(R.string.task_status_incompatible)
    TaskState.TimedOut -> stringResource(R.string.task_status_timed_out)
    TaskState.Interrupted -> stringResource(R.string.task_status_interrupted)
}
