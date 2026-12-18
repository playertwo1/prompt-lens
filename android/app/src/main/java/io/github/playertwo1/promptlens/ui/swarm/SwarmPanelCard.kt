package io.github.playertwo1.promptlens.ui.swarm

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.swarm.SwarmPanelState
import io.github.playertwo1.promptlens.swarm.SwarmSliceState

@Composable
fun SwarmPanelCard(
    state: SwarmPanelState,
    onPause: () -> Unit,
    onResume: () -> Unit,
    onCancelSlice: (String) -> Unit,
    onCancelAll: () -> Unit,
    modifier: Modifier = Modifier,
) {
    Card(modifier = modifier.fillMaxWidth()) {
        Column(
            modifier = Modifier.padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text(
                text = stringResource(R.string.swarm_panel_title),
                style = MaterialTheme.typography.titleMedium,
            )
            if (state.goal.isNotBlank()) {
                Text(
                    text = state.goal,
                    style = MaterialTheme.typography.bodyMedium,
                )
            }
            Text(
                text = stringResource(
                    R.string.swarm_panel_summary,
                    state.activeCount,
                    state.completedCount,
                    state.slices.size,
                ),
                style = MaterialTheme.typography.labelMedium,
            )

            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                if (state.isPaused) {
                    Button(onClick = onResume, enabled = !state.isCancelled) {
                        Text(stringResource(R.string.swarm_action_resume))
                    }
                } else {
                    OutlinedButton(onClick = onPause, enabled = !state.isCancelled) {
                        Text(stringResource(R.string.swarm_action_pause))
                    }
                }
                OutlinedButton(onClick = onCancelAll, enabled = !state.isCancelled) {
                    Text(stringResource(R.string.swarm_action_cancel_all))
                }
            }

            state.slices.forEach { slice ->
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    Column(modifier = Modifier.weight(1f)) {
                        Text(
                            text = "${slice.title} (${slice.specialty.name})",
                            style = MaterialTheme.typography.bodySmall,
                        )
                        val statusText = slice.waitReason?.let { "${slice.state.name} - $it" }
                            ?: slice.state.name
                        Text(
                            text = statusText,
                            style = MaterialTheme.typography.labelSmall,
                        )
                    }
                    if (slice.state != SwarmSliceState.COMPLETED &&
                        slice.state != SwarmSliceState.CANCELLED
                    ) {
                        TextButton(onClick = { onCancelSlice(slice.id) }) {
                            Text(stringResource(R.string.swarm_action_cancel_slice))
                        }
                    }
                }
            }
        }
    }
}
