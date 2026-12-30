package io.github.playertwo1.promptlens.ui.editor

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Icon
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.core.ContextLevel
import io.github.playertwo1.promptlens.core.TokenEncoding
import io.github.playertwo1.promptlens.core.TokenTreeNode
import io.github.playertwo1.promptlens.editor.EditorSession
import io.github.playertwo1.promptlens.editor.MAX_CONTEXT_LEVEL
import io.github.playertwo1.promptlens.editor.MIN_CONTEXT_LEVEL
import io.github.playertwo1.promptlens.editor.PayloadBuilder
import io.github.playertwo1.promptlens.editor.PayloadResult
import io.github.playertwo1.promptlens.editor.PayloadSource
import io.github.playertwo1.promptlens.editor.PreparedPayload
import io.github.playertwo1.promptlens.editor.contextLevelOf
import io.github.playertwo1.promptlens.ui.components.LensCaption
import io.github.playertwo1.promptlens.ui.components.LensCard
import io.github.playertwo1.promptlens.ui.components.LensIconButton
import io.github.playertwo1.promptlens.ui.components.LensNote
import io.github.playertwo1.promptlens.ui.components.LensPrimaryButton
import io.github.playertwo1.promptlens.ui.components.LensProgress
import io.github.playertwo1.promptlens.ui.components.LensSectionTitle
import io.github.playertwo1.promptlens.ui.components.LensTile
import io.github.playertwo1.promptlens.ui.skills.InstructionOriginsSection
import io.github.playertwo1.promptlens.ui.theme.LensTheme
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** Trecho da prévia mostrado na tela (o envio completo não é limitado por isto). */
private const val PREVIEW_CHARS = 4_000

/**
 * Contexto, nível e fontes (tela 03). Tudo vem do mesmo [PayloadBuilder] que o envio usa: as fontes
 * listadas são exatamente as que entram na prévia, já mascaradas.
 */
@Composable
fun ContextContent(
    session: EditorSession,
    onApply: () -> Unit,
) {
    val state by session.state.collectAsStateWithLifecycle()
    val tokenEncoding by session.tokenEncoding.collectAsStateWithLifecycle()
    val customTokenBudget by session.customTokenBudget.collectAsStateWithLifecycle()
    val draft = state.draft
    val colors = LensTheme.colors
    val level = contextLevelOf(draft.level)
    val result by produceState<PayloadResult?>(
        initialValue = null,
        draft,
        tokenEncoding,
        customTokenBudget,
    ) {
        value = withContext(Dispatchers.Default) { session.buildPreview(draft) }
    }

    LensScreenTitle(text = stringResource(R.string.context_title))

    Row(
        modifier = Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        LensCaption(stringResource(R.string.context_depth))
        Spacer(Modifier.weight(1f))
        Text(
            text = stringResource(
                R.string.context_depth_value,
                levelName(level),
                draft.level,
                MAX_CONTEXT_LEVEL,
            ),
            fontSize = 15.sp,
            fontWeight = FontWeight.SemiBold,
            color = colors.accent,
        )
    }
    Spacer(Modifier.height(8.dp))
    Row(
        modifier = Modifier.fillMaxWidth().selectableGroup(),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        (MIN_CONTEXT_LEVEL..MAX_CONTEXT_LEVEL).forEach { number ->
            val selected = number == draft.level
            Box(
                modifier = Modifier
                    .weight(1f)
                    .height(48.dp)
                    .clip(RoundedCornerShape(14.dp))
                    .background(if (selected) colors.accent.copy(alpha = SELECTED_ALPHA) else colors.surface)
                    .selectable(
                        selected = selected,
                        role = Role.RadioButton,
                        onClick = { session.setLevel(number) },
                    ),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    text = stringResource(R.string.context_level_number, number),
                    fontSize = 14.sp,
                    fontWeight = FontWeight.Bold,
                    color = if (selected) colors.accent else colors.text,
                )
            }
        }
    }
    Spacer(Modifier.height(8.dp))
    LensCaption(levelDescription(level))

    LensSectionTitle(text = stringResource(R.string.context_sources))
    val payload = (result as? PayloadResult.Ready)?.payload
    (result as? PayloadResult.Blocked)?.let { blocked -> LensNote(stringResource(improveFailureMessage(blocked.reason))) }
    if (payload != null) {
        SourceRows(payload = payload, draftName = stringResource(R.string.context_source_draft), onRemove = session::removeAttachment)
        if (payload.maskedSecrets > 0) {
            Spacer(Modifier.height(12.dp))
            LensNote(
                text = pluralStringResource(R.plurals.masked_secrets, payload.maskedSecrets, payload.maskedSecrets),
                borderColor = colors.approval,
            )
        }
    }

    Spacer(Modifier.height(12.dp))
    val activeBudget = payload?.budgetTokens ?: level.budget
    val usedTokens = payload?.usedTokens ?: 0
    LensCard {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(
                text = stringResource(R.string.context_budget_title),
                style = LensTheme.type.action,
                color = colors.text,
                modifier = Modifier.weight(1f),
            )
            if (payload != null && activeBudget > 0) {
                val fraction = (usedTokens.toFloat() / activeBudget).coerceIn(0f, 1f)
                // Rascunho pequeno com orçamento grande: 0% enganaria; qualquer uso não nulo mostra "<1%".
                val percent = (fraction * 100).toInt()
                Text(
                    text = if (percent == 0 && fraction > 0f) {
                        stringResource(R.string.context_budget_under_one)
                    } else {
                        stringResource(R.string.context_budget_percent, percent)
                    },
                    fontSize = 14.sp,
                    fontWeight = FontWeight.Bold,
                    color = colors.accent,
                )
            }
        }
        Spacer(Modifier.height(12.dp))
        val fraction = if (payload != null && activeBudget > 0) {
            (usedTokens.toFloat() / activeBudget).coerceIn(0f, 1f)
        } else {
            0f
        }
        LensProgress(fraction = fraction)
        Spacer(Modifier.height(8.dp))
        LensCaption(
            if (activeBudget > 0) {
                stringResource(R.string.context_budget_detail, usedTokens, activeBudget)
            } else {
                stringResource(R.string.context_budget_off)
            },
        )
        Spacer(Modifier.height(10.dp))
        BudgetOverrideControls(
            customBudget = customTokenBudget,
            onSelectBudget = session::setCustomTokenBudget,
        )
        Spacer(Modifier.height(10.dp))
        EncodingSelectorRow(
            selected = tokenEncoding,
            onSelect = session::setTokenEncoding,
        )
    }

    if (payload != null && payload.tokenTree.children.isNotEmpty()) {
        Spacer(Modifier.height(12.dp))
        TokenTreeCard(root = payload.tokenTree)
    }

    if (payload != null) {
        Spacer(Modifier.height(12.dp))
        LensSectionTitle(text = stringResource(R.string.preview_title))
        LensCaption(stringResource(R.string.preview_detail))
        Spacer(Modifier.height(8.dp))
        LensCard {
            val preview = payload.preview
            val shown = if (preview.length > PREVIEW_CHARS) preview.take(PREVIEW_CHARS) else preview
            Text(text = shown, style = LensTheme.type.code, color = colors.text)
            if (preview.length > PREVIEW_CHARS) {
                Spacer(Modifier.height(8.dp))
                LensCaption(stringResource(R.string.preview_truncated, PREVIEW_CHARS))
            }
        }
        Spacer(Modifier.height(8.dp))
        InstructionOriginsSection(origins = payload.origins)
    }

    Spacer(Modifier.height(16.dp))
    LensPrimaryButton(
        text = stringResource(R.string.action_apply_context),
        onClick = onApply,
        icon = R.drawable.ic_check,
    )
}

@Composable
private fun BudgetOverrideControls(
    customBudget: Int?,
    onSelectBudget: (Int?) -> Unit,
) {
    val colors = LensTheme.colors
    var budgetInput by remember(customBudget) { mutableStateOf(customBudget?.toString().orEmpty()) }
    val presets: List<Pair<Int?, String>> = listOf(
        null to stringResource(R.string.context_budget_default),
        BUDGET_PRESET_4K to "4k",
        BUDGET_PRESET_8K to "8k",
        BUDGET_PRESET_16K to "16k",
        BUDGET_PRESET_32K to "32k",
    )

    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        FlowRow(
            modifier = Modifier.fillMaxWidth().selectableGroup(),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            presets.forEach { (cap, label) ->
                val isSelected = customBudget == cap
                Box(
                    modifier = Modifier
                        .clip(RoundedCornerShape(10.dp))
                        .background(if (isSelected) colors.accent.copy(alpha = SELECTED_ALPHA) else colors.surface)
                        .selectable(
                            selected = isSelected,
                            role = Role.RadioButton,
                            onClick = { onSelectBudget(cap) },
                        )
                        .padding(horizontal = 10.dp, vertical = 6.dp),
                ) {
                    Text(
                        text = label,
                        fontSize = 12.sp,
                        fontWeight = if (isSelected) FontWeight.SemiBold else FontWeight.Normal,
                        color = if (isSelected) colors.accent else colors.text,
                    )
                }
            }
        }
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            OutlinedTextField(
                value = budgetInput,
                onValueChange = { raw -> budgetInput = raw.filter { it.isDigit() } },
                modifier = Modifier.weight(1f),
                singleLine = true,
                placeholder = {
                    Text(
                        text = stringResource(R.string.context_budget_custom_placeholder),
                        style = LensTheme.type.body,
                        color = colors.textSecondary,
                    )
                },
                label = {
                    Text(
                        text = stringResource(R.string.context_budget_custom_label),
                        fontSize = 12.sp,
                    )
                },
                textStyle = LensTheme.type.code,
                keyboardOptions = KeyboardOptions(
                    keyboardType = KeyboardType.Number,
                    imeAction = ImeAction.Done,
                ),
                keyboardActions = KeyboardActions(
                    onDone = { onSelectBudget(parseCustomTokenBudget(budgetInput)) },
                ),
                shape = LensTheme.shapes.control,
                colors = OutlinedTextFieldDefaults.colors(
                    focusedTextColor = colors.text,
                    unfocusedTextColor = colors.text,
                    focusedBorderColor = colors.accent,
                    unfocusedBorderColor = colors.divider,
                    cursorColor = colors.accent,
                ),
            )
            Box(
                modifier = Modifier
                    .clip(RoundedCornerShape(10.dp))
                    .background(colors.accent.copy(alpha = SELECTED_ALPHA))
                    .clickable { onSelectBudget(parseCustomTokenBudget(budgetInput)) }
                    .padding(horizontal = 12.dp, vertical = 10.dp),
            ) {
                Text(
                    text = stringResource(R.string.context_budget_apply),
                    fontSize = 12.sp,
                    fontWeight = FontWeight.SemiBold,
                    color = colors.accent,
                )
            }
        }
    }
}

@Composable
private fun EncodingSelectorRow(
    selected: TokenEncoding,
    onSelect: (TokenEncoding) -> Unit,
) {
    val colors = LensTheme.colors
    Column(
        modifier = Modifier.fillMaxWidth(),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        LensCaption(stringResource(R.string.context_encoding_title))
        FlowRow(
            modifier = Modifier.fillMaxWidth().selectableGroup(),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            TokenEncoding.entries.forEach { enc ->
                val isSelected = enc == selected
                Box(
                    modifier = Modifier
                        .clip(RoundedCornerShape(10.dp))
                        .background(if (isSelected) colors.accent.copy(alpha = SELECTED_ALPHA) else colors.surface)
                        .selectable(
                            selected = isSelected,
                            role = Role.RadioButton,
                            onClick = { onSelect(enc) },
                        )
                        .padding(horizontal = 10.dp, vertical = 6.dp),
                ) {
                    Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                        Text(
                            text = stringResource(encodingLabelRes(enc)),
                            fontSize = 12.sp,
                            fontWeight = if (isSelected) FontWeight.SemiBold else FontWeight.Medium,
                            color = if (isSelected) colors.accent else colors.text,
                        )
                        Text(
                            text = enc.wireName,
                            fontSize = 10.sp,
                            style = LensTheme.type.code,
                            color = if (isSelected) {
                                colors.accent.copy(alpha = SECONDARY_LABEL_ALPHA)
                            } else {
                                colors.textSecondary
                            },
                        )
                    }
                }
            }
        }
    }
}

internal fun encodingLabelRes(encoding: TokenEncoding): Int = when (encoding) {
    TokenEncoding.O200kBase -> R.string.context_encoding_o200k_label
    TokenEncoding.Cl100kBase -> R.string.context_encoding_cl100k_label
}

internal fun parseCustomTokenBudget(raw: String): Int? = raw.trim().toIntOrNull()?.takeIf { it > 0 }

private fun filterTokenTree(node: TokenTreeNode, minTokens: Int): TokenTreeNode? {
    if (node.tokens < minTokens && node.path.isNotEmpty()) return null
    if (!node.isDir) return node
    val kept = node.children.mapNotNull { filterTokenTree(it, minTokens) }
    return node.copy(children = kept)
}

private fun flattenTokenTree(
    node: TokenTreeNode,
    depth: Int,
    collapsed: Set<String>,
    out: MutableList<Pair<TokenTreeNode, Int>>,
) {
    node.children.forEach { child ->
        out += child to depth
        if (child.isDir && child.path !in collapsed) {
            flattenTokenTree(child, depth + 1, collapsed, out)
        }
    }
}

@Composable
private fun TokenTreeCard(root: TokenTreeNode) {
    val colors = LensTheme.colors
    var expanded by remember { mutableStateOf(false) }
    var minTokens by remember { mutableIntStateOf(0) }
    var collapsedDirs by remember { mutableStateOf(emptySet<String>()) }

    LensCard {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .clickable { expanded = !expanded },
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = if (expanded) "▾ " else "▸ ",
                style = LensTheme.type.code,
                color = colors.accent,
            )
            Text(
                text = stringResource(R.string.context_token_tree_title),
                style = LensTheme.type.action,
                color = colors.text,
                modifier = Modifier.weight(1f),
            )
            LensCaption(stringResource(R.string.context_token_tree_tokens, root.tokens))
        }
        if (expanded) {
            Spacer(Modifier.height(10.dp))
            val thresholds = listOf(
                0 to stringResource(R.string.context_token_tree_all),
                100 to "≥100t",
                500 to "≥500t",
                1000 to "≥1kt",
            )
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                thresholds.forEach { (value, label) ->
                    val active = minTokens == value
                    Box(
                        modifier = Modifier
                            .clip(RoundedCornerShape(10.dp))
                            .background(if (active) colors.accent.copy(alpha = SELECTED_ALPHA) else colors.surface)
                            .clickable { minTokens = value }
                            .padding(horizontal = 8.dp, vertical = 4.dp),
                    ) {
                        Text(
                            text = label,
                            fontSize = 12.sp,
                            fontWeight = if (active) FontWeight.SemiBold else FontWeight.Normal,
                            color = if (active) colors.accent else colors.text,
                        )
                    }
                }
            }
            Spacer(Modifier.height(8.dp))
            val filtered = remember(root, minTokens) { filterTokenTree(root, minTokens) }
            val rows = remember(filtered, collapsedDirs) {
                mutableListOf<Pair<TokenTreeNode, Int>>().also { list ->
                    if (filtered != null) flattenTokenTree(filtered, 0, collapsedDirs, list)
                }
            }
            if (rows.isEmpty()) {
                LensCaption(stringResource(R.string.context_token_tree_empty))
            } else {
                rows.forEach { (node, depth) ->
                    val isCollapsed = node.isDir && node.path in collapsedDirs
                    val glyph = when {
                        !node.isDir -> "  "
                        isCollapsed -> "▸ "
                        else -> "▾ "
                    }
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .let { mod ->
                                if (node.isDir) {
                                    mod.clickable {
                                        collapsedDirs = if (node.path in collapsedDirs) {
                                            collapsedDirs - node.path
                                        } else {
                                            collapsedDirs + node.path
                                        }
                                    }
                                } else {
                                    mod
                                }
                            }
                            .padding(start = (depth * 14).dp, top = 3.dp, bottom = 3.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            text = "$glyph${node.name}",
                            style = LensTheme.type.code,
                            fontWeight = if (node.isDir) FontWeight.SemiBold else FontWeight.Normal,
                            color = colors.text,
                            modifier = Modifier.weight(1f),
                        )
                        LensCaption(stringResource(R.string.context_token_tree_tokens, node.tokens))
                    }
                }
            }
        }
    }
}

@Composable
private fun SourceRows(
    payload: PreparedPayload,
    draftName: String,
    onRemove: (String) -> Unit,
) {
    payload.sources.forEachIndexed { index, source ->
        if (index > 0) LensRowDivider()
        if (source.attachmentId == null) {
            SourceRow(
                title = draftName,
                supporting = stringResource(R.string.context_source_draft_detail, source.chars, source.estimatedTokens),
                notes = emptyList(),
                onRemove = null,
            )
        } else {
            SourceRow(
                title = source.name,
                supporting = stringResource(R.string.context_attachment_detail, source.chars, source.estimatedTokens),
                notes = sourceNotes(source),
                onRemove = { onRemove(source.attachmentId) },
                removeLabel = stringResource(R.string.remove_source_cd, source.name),
            )
        }
    }
    payload.omittedSources.forEach { name ->
        LensRowDivider()
        SourceRow(
            title = name,
            supporting = stringResource(R.string.context_source_omitted),
            notes = emptyList(),
            onRemove = null,
            included = false,
        )
    }
}

@Composable
private fun sourceNotes(source: PayloadSource): List<String> = buildList {
    if (source.truncated) add(stringResource(R.string.context_source_truncated))
    if (source.maskedSecrets > 0) {
        add(pluralStringResource(R.plurals.masked_secrets, source.maskedSecrets, source.maskedSecrets))
    }
}

@Composable
private fun SourceRow(
    title: String,
    supporting: String,
    notes: List<String>,
    onRemove: (() -> Unit)?,
    removeLabel: String = "",
    included: Boolean = true,
) {
    val colors = LensTheme.colors
    Row(
        modifier = Modifier.fillMaxWidth().padding(vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        LensTile(icon = R.drawable.ic_file, tint = if (included) colors.text else colors.control)
        Spacer(Modifier.width(13.dp))
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = title,
                style = LensTheme.type.action,
                color = if (included) colors.text else colors.control,
            )
            Spacer(Modifier.height(4.dp))
            LensCaption(supporting)
            notes.forEach { note -> LensCaption(note, color = colors.approval) }
        }
        if (onRemove != null) {
            LensIconButton(
                painter = painterResource(R.drawable.ic_close),
                contentDescription = removeLabel,
                onClick = onRemove,
                tint = colors.textSecondary,
            )
        } else if (included) {
            Box(
                Modifier
                    .size(32.dp)
                    .clip(RoundedCornerShape(8.dp))
                    .background(colors.success.copy(alpha = 0.12f)),
                contentAlignment = Alignment.Center,
            ) {
                Icon(
                    painter = painterResource(R.drawable.ic_check),
                    contentDescription = stringResource(R.string.context_source_included),
                    tint = colors.success,
                    modifier = Modifier.size(16.dp),
                )
            }
        }
    }
}

@Composable
private fun levelName(level: ContextLevel): String = stringResource(
    when (level) {
        ContextLevel.Off -> R.string.context_level_off
        ContextLevel.Basic -> R.string.context_level_basic
        ContextLevel.Standard -> R.string.context_level_standard
        ContextLevel.Deep -> R.string.context_level_deep
        ContextLevel.Max -> R.string.context_level_max
    },
)

@Composable
private fun levelDescription(level: ContextLevel): String = when (level) {
    ContextLevel.Off -> stringResource(R.string.context_off_note)
    else -> stringResource(R.string.context_level_budget, level.budget)
}

private const val SELECTED_ALPHA = 0.16f
private const val SECONDARY_LABEL_ALPHA = 0.75f
private const val BUDGET_PRESET_4K = 4_000
private const val BUDGET_PRESET_8K = 8_000
private const val BUDGET_PRESET_16K = 16_000
private const val BUDGET_PRESET_32K = 32_000
