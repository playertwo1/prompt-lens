package io.github.playertwo1.promptlens.ui.project

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Checkbox
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.project.FileChange
import io.github.playertwo1.promptlens.project.ProjectChangeset
import io.github.playertwo1.promptlens.project.ProjectRepositoryState
import io.github.playertwo1.promptlens.ui.components.LensCard
import io.github.playertwo1.promptlens.ui.components.LensChip
import io.github.playertwo1.promptlens.ui.components.LensPrimaryButton
import io.github.playertwo1.promptlens.ui.components.LensSecondaryButton
import io.github.playertwo1.promptlens.ui.theme.LensTheme

/**
 * Seletor de projeto para o balão e para a aba Projetos:
 * oferece Sem projeto, Abrir pasta, Recentes, Esquecer pasta e aviso de acesso revogado.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun ProjectSelectorSection(
    state: ProjectRepositoryState,
    onOpenFolder: () -> Unit,
    onSelectNone: () -> Unit,
    onSelectRecent: (String) -> Unit,
    onForgetProject: (String) -> Unit,
    modifier: Modifier = Modifier,
    onCreateProject: ((String) -> Unit)? = null,
    onOpenSources: ((String) -> Unit)? = null,
) {
    var naming by rememberSaveable { mutableStateOf(false) }
    if (naming && onCreateProject != null) {
        NewProjectDialog(
            onCreate = {
                naming = false
                onCreateProject(it)
            },
            onDismiss = { naming = false },
        )
    }
    LensCard(modifier = modifier.fillMaxWidth()) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Text(
                text = stringResource(R.string.project_active_label),
                style = LensTheme.type.caption,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Text(
                text = state.activeProject?.name ?: stringResource(R.string.project_none),
                style = LensTheme.type.action,
                color = LensTheme.colors.text,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )

            state.accessRevokedWarning?.let { warning ->
                Text(
                    text = warning,
                    style = LensTheme.type.caption,
                    color = MaterialTheme.colorScheme.error,
                )
            }

            val hasActiveProject = state.activeProject != null
            FlowRow(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                if (hasActiveProject && onOpenSources != null) {
                    LensPrimaryButton(
                        text = stringResource(R.string.sources_open),
                        onClick = { state.activeProject?.let { onOpenSources(it.id) } },
                        icon = R.drawable.ic_file,
                    )
                }
                if (hasActiveProject && onOpenSources != null) {
                    LensSecondaryButton(
                        text = stringResource(R.string.project_open_folder),
                        onClick = onOpenFolder,
                        fillMaxWidth = false,
                    )
                } else {
                    LensPrimaryButton(
                        text = stringResource(R.string.project_open_folder),
                        onClick = onOpenFolder,
                        fillMaxWidth = !hasActiveProject,
                    )
                }
                if (onCreateProject != null) {
                    LensSecondaryButton(
                        text = stringResource(R.string.project_create),
                        onClick = { naming = true },
                        fillMaxWidth = !hasActiveProject,
                    )
                }
                if (hasActiveProject) {
                    LensSecondaryButton(
                        text = stringResource(R.string.project_none),
                        onClick = onSelectNone,
                        fillMaxWidth = false,
                    )
                }
            }

            if (state.recentProjects.isNotEmpty()) {
                Text(
                    text = stringResource(R.string.project_recents),
                    style = LensTheme.type.caption,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                state.recentProjects.forEach { project ->
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        LensChip(
                            label = project.name,
                            modifier = Modifier
                                .weight(1f)
                                .clickable(role = Role.Button) { onSelectRecent(project.id) },
                        )
                        val forget = stringResource(if (project.hasFolder) R.string.project_forget else R.string.project_forget_local)
                        TextButton(onClick = { onForgetProject(project.id) }) {
                            Text(
                                text = forget,
                                style = LensTheme.type.caption,
                                modifier = Modifier.semantics { contentDescription = "$forget: ${project.name}" },
                            )
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun NewProjectDialog(onCreate: (String) -> Unit, onDismiss: () -> Unit) {
    var name by rememberSaveable { mutableStateOf("") }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.project_create_title)) },
        text = {
            OutlinedTextField(
                value = name,
                onValueChange = { name = it },
                label = { Text(stringResource(R.string.project_create_label)) },
                supportingText = { Text(stringResource(R.string.project_create_body)) },
                singleLine = true,
            )
        },
        confirmButton = {
            TextButton(onClick = { onCreate(name) }, enabled = name.isNotBlank()) { Text(stringResource(R.string.project_create_confirm)) }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text(stringResource(R.string.action_cancel)) } },
    )
}

/**
 * Revisão de changeset com seleção parcial, rejeição por arquivo e expansão em tela cheia (A8a.4).
 */
@Composable
fun ChangesetReviewCard(
    changeset: ProjectChangeset,
    onToggleSelect: (String, Boolean) -> Unit,
    onRejectFile: (String) -> Unit,
    onApplySelected: () -> Unit,
    modifier: Modifier = Modifier,
) {
    var expandedChange by remember { mutableStateOf<FileChange?>(null) }

    expandedChange?.let { change ->
        FullscreenDiffDialog(
            change = change,
            onDismiss = { expandedChange = null },
        )
    }

    LensCard(modifier = modifier.fillMaxWidth()) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text(
                text = stringResource(R.string.project_diff_title, changeset.changes.size),
                style = LensTheme.type.action,
                color = LensTheme.colors.text,
            )

            changeset.changes.forEach { change ->
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .background(LensTheme.colors.surface)
                        .padding(8.dp),
                    verticalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Checkbox(
                            checked = change.selected && !change.rejected,
                            enabled = !change.rejected,
                            onCheckedChange = { checked -> onToggleSelect(change.relativePath, checked) },
                        )
                        Column(modifier = Modifier.weight(1f)) {
                            Text(
                                text = change.relativePath,
                                style = LensTheme.type.action,
                                color = LensTheme.colors.text,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            Text(
                                text = change.rationale,
                                style = LensTheme.type.caption,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        TextButton(onClick = { expandedChange = change }) {
                            Text(stringResource(R.string.project_diff_expand))
                        }
                        TextButton(
                            onClick = { onRejectFile(change.relativePath) },
                            enabled = !change.rejected,
                        ) {
                            Text(
                                if (change.rejected) {
                                    stringResource(R.string.project_diff_rejected)
                                } else {
                                    stringResource(R.string.project_diff_reject)
                                },
                            )
                        }
                    }
                    DiffPreviewBlock(
                        original = change.originalContent,
                        updated = change.newContent,
                        maxLines = 8,
                    )
                }
            }

            if (changeset.selectedChanges.isNotEmpty()) {
                LensPrimaryButton(
                    text = stringResource(R.string.project_diff_apply),
                    onClick = onApplySelected,
                    modifier = Modifier.fillMaxWidth(),
                )
            }
        }
    }
}

@Composable
private fun FullscreenDiffDialog(
    change: FileChange,
    onDismiss: () -> Unit,
) {
    Dialog(
        onDismissRequest = onDismiss,
        properties = DialogProperties(usePlatformDefaultWidth = false),
    ) {
        Surface(
            modifier = Modifier.fillMaxSize(),
            color = LensTheme.colors.background,
        ) {
            Column(
                modifier = Modifier
                    .fillMaxSize()
                    .padding(16.dp),
            ) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        text = change.relativePath,
                        style = LensTheme.type.action,
                        color = LensTheme.colors.text,
                        modifier = Modifier.weight(1f),
                    )
                    TextButton(onClick = onDismiss) {
                        Text(stringResource(R.string.conversa_preview_collapse))
                    }
                }
                Spacer(modifier = Modifier.height(8.dp))
                Column(
                    modifier = Modifier
                        .weight(1f)
                        .verticalScroll(rememberScrollState()),
                ) {
                    DiffPreviewBlock(
                        original = change.originalContent,
                        updated = change.newContent,
                        maxLines = Int.MAX_VALUE,
                    )
                }
            }
        }
    }
}

@Composable
private fun DiffPreviewBlock(
    original: String,
    updated: String,
    maxLines: Int,
) {
    val lines = remember(original, updated) { buildSimpleDiffLines(original, updated) }
    val visible = if (lines.size > maxLines) lines.take(maxLines) else lines
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .horizontalScroll(rememberScrollState())
            .padding(4.dp),
    ) {
        visible.forEach { line ->
            val color = when {
                line.startsWith("+") -> MaterialTheme.colorScheme.primary
                line.startsWith("-") -> MaterialTheme.colorScheme.error
                else -> MaterialTheme.colorScheme.onSurfaceVariant
            }
            Text(
                text = line,
                style = LensTheme.type.caption.copy(fontFamily = FontFamily.Monospace),
                color = color,
            )
        }
    }
}

private fun buildSimpleDiffLines(original: String, updated: String): List<String> {
    val oldLines = original.lines()
    val newLines = updated.lines()
    val out = mutableListOf<String>()
    val max = maxOf(oldLines.size, newLines.size)
    for (i in 0 until max) {
        val o = oldLines.getOrNull(i)
        val n = newLines.getOrNull(i)
        if (o == n) {
            if (o != null) out.add("  $o")
        } else {
            if (o != null) out.add("- $o")
            if (n != null) out.add("+ $n")
        }
    }
    return out
}
