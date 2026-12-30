package io.github.playertwo1.promptlens.ui.editor

import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Intent
import android.os.Build
import android.os.PersistableBundle
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.annotation.StringRes
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.agent.AgentUseCases
import io.github.playertwo1.promptlens.editor.EditorSession
import io.github.playertwo1.promptlens.editor.FreshReaderError
import io.github.playertwo1.promptlens.editor.FreshReaderState
import io.github.playertwo1.promptlens.editor.ImproveState
import io.github.playertwo1.promptlens.editor.ResultSource
import io.github.playertwo1.promptlens.ui.agent.SendToAgentConfirm
import io.github.playertwo1.promptlens.ui.components.LensCaption
import io.github.playertwo1.promptlens.ui.components.LensCard
import io.github.playertwo1.promptlens.ui.components.LensPrimaryButton
import io.github.playertwo1.promptlens.ui.components.LensSecondaryButton
import io.github.playertwo1.promptlens.ui.components.LensSegmented
import io.github.playertwo1.promptlens.ui.components.MarkdownBlocks
import io.github.playertwo1.promptlens.ui.components.MdBlock
import io.github.playertwo1.promptlens.ui.components.inlineMarkdown
import io.github.playertwo1.promptlens.ui.components.parseMarkdown
import io.github.playertwo1.promptlens.ui.theme.LensTheme
import kotlinx.coroutines.delay

/** Seção de resultado. [title] é o título do documento inteiro, que não recebe número. */
internal data class ResultSection(val heading: String?, val blocks: List<MdBlock>, val title: Boolean = false)

/** Divide pelos títulos do Markdown. Sem eles, vale "Título" seguido de corpo em cada parágrafo. */
internal fun parseResultSections(text: String): List<ResultSection> {
    val blocks = parseMarkdown(text)
    val headings = blocks.filterIsInstance<MdBlock.Heading>()
    if (headings.isEmpty()) return plainSections(blocks)
    val first = headings.first()
    val hasTitle = blocks.first() == first && headings.size > 1 && headings.drop(1).all { it.level > first.level }
    val level = if (hasTitle) headings.drop(1).minOf { it.level } else headings.minOf { it.level }
    val sections = mutableListOf<ResultSection>()
    blocks.forEachIndexed { index, block ->
        when {
            index == 0 && hasTitle -> sections += ResultSection(first.text, emptyList(), title = true)
            block is MdBlock.Heading && block.level <= level -> sections += ResultSection(block.text, emptyList())
            sections.isEmpty() -> sections += ResultSection(null, listOf(block))
            else -> sections[sections.lastIndex] = sections.last().let { it.copy(blocks = it.blocks + block) }
        }
    }
    return sections
}

private fun plainSections(blocks: List<MdBlock>): List<ResultSection> {
    val sections = mutableListOf<ResultSection>()
    blocks.forEach { block ->
        val lines = (block as? MdBlock.Paragraph)?.text?.lines().orEmpty()
        when {
            lines.size >= 2 && lines.first().length <= MAX_HEADING_LENGTH ->
                sections += ResultSection(lines.first(), listOf(MdBlock.Paragraph(lines.drop(1).joinToString("\n"))))
            block is MdBlock.Paragraph || sections.isEmpty() -> sections += ResultSection(null, listOf(block))
            // Lista, código e tabela pertencem ao parágrafo que os apresenta.
            else -> sections[sections.lastIndex] = sections.last().let { it.copy(blocks = it.blocks + block) }
        }
    }
    return sections
}

private const val MAX_HEADING_LENGTH = 60

/**
 * Resultado da melhoria (tela 02). Mostra só quando a operação está [ImproveState.Done].
 * O original é o rascunho atual, que qualquer mudança invalida junto com o resultado.
 */
@Composable
fun ResultContent(
    session: EditorSession,
    onAccepted: () -> Unit,
    modifier: Modifier = Modifier,
    onShared: () -> Unit = {},
    /**
     * Modo do balão: sem "Enviar ao agente" e sem "Compartilhar"; as ações são Usar, Copiar e Voltar ao original.
     * Copiar só copia (o resultado continua aberto); Usar aplica ao rascunho; Voltar descarta o resultado.
     */
    compact: Boolean = false,
    /** Destino de "Enviar ao agente". Nulo esconde a ação (o texto segue só no editor). */
    agents: AgentUseCases? = null,
    /** Chamado com o id da conversa criada e enviada. */
    onSentToAgent: (String) -> Unit = {},
) {
    val state by session.state.collectAsStateWithLifecycle()
    val result = (state.operation as? ImproveState.Done)?.result
        ?: (state.operation as? ImproveState.Running)?.previousResult
        ?: return
    val isRunning = state.operation is ImproveState.Running
    val context = LocalContext.current
    var tab by rememberSaveable { mutableIntStateOf(TAB_RESULT) }
    var confirming by rememberSaveable { mutableStateOf(false) }
    var refinement by rememberSaveable(result.draftId, result.revision, result.text) { mutableStateOf("") }
    var focusTick by remember { mutableIntStateOf(0) }
    val refineFocus = remember { FocusRequester() }
    LaunchedEffect(focusTick) {
        if (focusTick > 0) refineFocus.requestFocus()
    }
    val useCases = agents
    if (confirming && useCases != null) {
        // Confirmação do envio (destino, projeto e conteúdo mascarado) no mesmo painel, sem diálogo.
        SendToAgentConfirm(
            useCases = useCases,
            text = state.resultEdit ?: result.text,
            onCancel = { confirming = false },
            onSent = {
                confirming = false
                onSentToAgent(it)
            },
        )
        return
    }
    val current = state.resultEdit ?: result.text
    val correctionIntro = stringResource(R.string.fidelity_correction_intro)
    var copyCount by remember(current) { mutableIntStateOf(0) }
    var copied by remember(current) { mutableStateOf(false) }
    LaunchedEffect(compact, current, copyCount) {
        if (compact && copyCount > 0) {
            copied = true
            delay(COPY_CONFIRMATION_MS)
            copied = false
        }
    }
    val clipLabel = stringResource(R.string.clip_result_label)
    val shareTitle = stringResource(R.string.share_chooser_title)
    val shareLauncher = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) {
        // Cancelar o seletor só volta ao rascunho; nada foi alterado.
        onShared()
    }

    Column(modifier = modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            val dot = if (result.source is ResultSource.Synthetic) LensTheme.colors.activity else LensTheme.colors.success
            Box(Modifier.size(8.dp).background(dot, CircleShape))
            Spacer(Modifier.width(8.dp))
            LensCaption(sourceLabel(result.source))
        }
        Text(
            text = stringResource(R.string.result_title),
            style = LensTheme.type.title,
            color = LensTheme.colors.text,
            modifier = Modifier.padding(top = 2.dp),
        )
        LensSegmented(
            options = listOf(
                stringResource(R.string.result_tab_result),
                stringResource(R.string.result_tab_original),
                stringResource(R.string.result_tab_edit),
            ),
            selectedIndex = tab,
            onSelect = { tab = it },
        )
        when (tab) {
            TAB_RESULT -> if (compact) ResultSections(text = current) else DraftLens(draft = state.draft.text, result = current)
            TAB_ORIGINAL -> OriginalText(text = state.draft.text)
            else -> EditResult(value = current, onChange = session::editResult)
        }
        FidelityPanel(
            result = result,
            enabled = !isRunning,
            onPrepareCorrection = { correction ->
                refinement = mergeCorrectionIntoRefinement(refinement, correction, correctionIntro)
                focusTick += 1
            },
        )
        RefinementComposer(
            value = refinement,
            onValueChange = { refinement = it },
            onSubmit = { session.refine(refinement) },
            isRunning = isRunning,
            focusRequester = refineFocus,
        )
        if (compact) {
            LensPrimaryButton(
                text = stringResource(R.string.action_use_result),
                onClick = {
                    session.acceptResult()
                    onAccepted()
                },
                enabled = !isRunning,
                icon = R.drawable.ic_check,
            )
            LensSecondaryButton(
                text = stringResource(R.string.action_send_to_agent),
                onClick = { confirming = true },
                enabled = agents != null,
                icon = R.drawable.ic_send,
            )
            LensSecondaryButton(
                text = stringResource(if (copied) R.string.action_copied else R.string.action_copy),
                onClick = {
                    val clipboard = context.getSystemService(ClipboardManager::class.java)
                    if (clipboard != null) {
                        clipboard.setPrimaryClip(clipFor(clipLabel, current, sensitive = result.sensitive))
                        copyCount += 1
                    }
                },
                modifier = Modifier.semantics {
                    if (copied) liveRegion = LiveRegionMode.Polite
                },
                icon = if (copied) R.drawable.ic_check else R.drawable.ic_copy,
            )
            LensSecondaryButton(
                text = stringResource(R.string.action_back_to_original),
                onClick = {
                    session.dismissResult()
                    onAccepted()
                },
                icon = R.drawable.ic_back,
            )
        } else {
            LensPrimaryButton(
                text = stringResource(R.string.action_send_to_agent),
                onClick = { confirming = true },
                enabled = agents != null,
                icon = R.drawable.ic_send,
            )
            if (agents == null) LensCaption(stringResource(R.string.send_to_agent_unavailable))
            LensSecondaryButton(
                text = stringResource(R.string.action_copy_and_back),
                onClick = {
                    val clipboard = context.getSystemService(ClipboardManager::class.java)
                    clipboard?.setPrimaryClip(clipFor(clipLabel, current, sensitive = result.sensitive))
                    session.acceptResult()
                    onAccepted()
                },
                icon = R.drawable.ic_copy,
            )
            LensSecondaryButton(
                text = stringResource(R.string.action_share),
                onClick = {
                    val send = Intent(Intent.ACTION_SEND).apply {
                        type = "text/plain"
                        putExtra(Intent.EXTRA_TEXT, current)
                    }
                    shareLauncher.launch(Intent.createChooser(send, shareTitle))
                },
                icon = R.drawable.ic_send,
            )
        }
        if (tab == TAB_RESULT) {
            FreshReaderSection(
                freshReader = state.freshReader,
                current = current,
                enabled = !isRunning,
                onRun = session::runFreshReader,
                onCancel = session::cancelFreshReader,
                onDismiss = session::dismissFreshReader,
            )
        }
    }
}

/**
 * Clipe da cópia por gesto. Quando houve segredo mascarado, marca o conteúdo como sensível para o
 * sistema não exibi-lo em prévias de área de transferência (Android 13+).
 */
internal fun clipFor(label: String, text: String, sensitive: Boolean): ClipData {
    val clip = ClipData.newPlainText(label, text)
    if (sensitive && Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
        clip.description.extras = PersistableBundle().apply {
            putBoolean(ClipDescription.EXTRA_IS_SENSITIVE, true)
        }
    }
    return clip
}

@Composable
internal fun ResultSections(text: String) {
    val colors = LensTheme.colors
    val sections = remember(text) { parseResultSections(text) }
    var numbered = 0
    Column {
        sections.forEachIndexed { index, section ->
            if (index > 0) LensRowDivider()
            Row(
                modifier = Modifier.fillMaxWidth().padding(vertical = 14.dp),
                verticalAlignment = Alignment.Top,
            ) {
                if (section.heading != null && !section.title) {
                    numbered += 1
                    Text(
                        text = stringResource(R.string.result_section_index, numbered),
                        style = LensTheme.type.code,
                        color = colors.accent,
                    )
                    Spacer(Modifier.width(12.dp))
                }
                Column(modifier = Modifier.weight(1f)) {
                    if (section.heading != null) {
                        Text(
                            text = remember(section.heading) { inlineMarkdown(section.heading) },
                            style = if (section.title) LensTheme.type.appName else LensTheme.type.action,
                            color = colors.text,
                            modifier = Modifier.semantics { heading() },
                        )
                        if (section.blocks.isNotEmpty()) Spacer(Modifier.size(4.dp))
                    }
                    MarkdownBlocks(
                        blocks = section.blocks,
                        color = if (section.heading != null) colors.textSecondary else colors.text,
                    )
                }
            }
        }
    }
}

@Composable
private fun OriginalText(text: String) {
    Text(
        text = text,
        style = LensTheme.type.body,
        color = LensTheme.colors.textSecondary,
        modifier = Modifier.fillMaxWidth().padding(vertical = 8.dp),
    )
}

@Composable
private fun EditResult(value: String, onChange: (String) -> Unit) {
    val colors = LensTheme.colors
    val fieldState: TextFieldState = rememberSessionFieldState(value = value, onChange = onChange)
    BasicTextField(
        state = fieldState,
        textStyle = LensTheme.type.editor.copy(color = colors.text),
        cursorBrush = SolidColor(colors.accent),
        modifier = Modifier
            .fillMaxWidth()
            .background(colors.surface, LensTheme.shapes.editor)
            .padding(16.dp),
    )
}

@Composable
private fun RefinementComposer(
    value: String,
    onValueChange: (String) -> Unit,
    onSubmit: () -> Unit,
    isRunning: Boolean,
    focusRequester: FocusRequester,
) {
    val colors = LensTheme.colors
    LensCard(modifier = Modifier.testTag("refinement_composer")) {
        Column(
            modifier = Modifier.fillMaxWidth(),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            LensCaption(stringResource(R.string.result_refine_label))
            BasicTextField(
                value = value,
                onValueChange = onValueChange,
                enabled = !isRunning,
                textStyle = LensTheme.type.body.copy(color = colors.text),
                cursorBrush = SolidColor(colors.accent),
                modifier = Modifier
                    .fillMaxWidth()
                    .focusRequester(focusRequester)
                    .background(colors.surface, LensTheme.shapes.editor)
                    .padding(12.dp)
                    .testTag("refinement_input"),
                decorationBox = { inner ->
                    if (value.isEmpty()) {
                        Text(
                            text = stringResource(R.string.result_refine_hint),
                            style = LensTheme.type.body,
                            color = colors.textSecondary,
                        )
                    }
                    inner()
                },
            )
            LensSecondaryButton(
                text = stringResource(if (isRunning) R.string.result_refining else R.string.result_refine_action),
                onClick = onSubmit,
                enabled = !isRunning && value.isNotBlank(),
                icon = R.drawable.ic_spark,
                modifier = Modifier.testTag("refinement_submit"),
            )
        }
    }
}

@StringRes
internal fun freshReaderErrorMessage(error: FreshReaderError): Int = when (error) {
    is FreshReaderError.Failed -> improveFailureMessage(error.reason)
    FreshReaderError.EmptyResponse -> R.string.fresh_reader_error_empty
    FreshReaderError.Unexpected -> R.string.fresh_reader_error_unexpected
}

@Composable
private fun FreshReaderSection(
    freshReader: FreshReaderState,
    current: String,
    enabled: Boolean,
    onRun: () -> Unit,
    onCancel: () -> Unit,
    onDismiss: () -> Unit,
) {
    val active = freshReader.forText == current &&
        (freshReader.busy || freshReader.output != null || freshReader.error != null)
    LensSecondaryButton(
        text = stringResource(R.string.fresh_reader_btn),
        onClick = onRun,
        enabled = enabled && !freshReader.busy && current.isNotBlank(),
        modifier = Modifier.testTag("fresh_reader_btn"),
    )
    if (active) {
        FreshReaderCard(
            freshReader = freshReader,
            onCancel = onCancel,
            onDismiss = onDismiss,
        )
    }
}

@Composable
private fun FreshReaderCard(
    freshReader: FreshReaderState,
    onCancel: () -> Unit,
    onDismiss: () -> Unit,
) {
    LensCard(modifier = Modifier.fillMaxWidth().testTag("fresh_reader_card")) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = stringResource(R.string.fresh_reader_title),
                style = LensTheme.type.action,
                color = LensTheme.colors.text,
                modifier = Modifier
                    .weight(1f)
                    .semantics { heading() }
                    .testTag("fresh_reader_title"),
            )
            if (freshReader.busy) {
                TextButton(
                    onClick = onCancel,
                    modifier = Modifier.testTag("fresh_reader_cancel"),
                ) {
                    Text(
                        text = stringResource(R.string.action_cancel),
                        style = LensTheme.type.caption,
                        color = LensTheme.colors.accent,
                    )
                }
            } else {
                TextButton(
                    onClick = onDismiss,
                    modifier = Modifier.testTag("fresh_reader_dismiss"),
                ) {
                    Text(
                        text = stringResource(R.string.fresh_reader_dismiss),
                        style = LensTheme.type.caption,
                        color = LensTheme.colors.accent,
                    )
                }
            }
        }
        LensCaption(stringResource(R.string.fresh_reader_hint))
        when {
            freshReader.busy -> Text(
                text = stringResource(R.string.fresh_reader_loading),
                style = LensTheme.type.body,
                color = LensTheme.colors.textSecondary,
                modifier = Modifier
                    .padding(top = 6.dp)
                    .semantics { liveRegion = LiveRegionMode.Polite }
                    .testTag("fresh_reader_loading"),
            )
            freshReader.error != null -> Text(
                text = stringResource(freshReaderErrorMessage(freshReader.error)),
                style = LensTheme.type.body,
                color = LensTheme.colors.activity,
                modifier = Modifier
                    .padding(top = 6.dp)
                    .semantics { liveRegion = LiveRegionMode.Polite }
                    .testTag("fresh_reader_error"),
            )
            freshReader.output != null -> SelectionContainer(
                modifier = Modifier
                    .padding(top = 6.dp)
                    .semantics { liveRegion = LiveRegionMode.Polite }
                    .testTag("fresh_reader_output"),
            ) {
                Text(
                    text = freshReader.output,
                    style = LensTheme.type.body,
                    color = LensTheme.colors.textSecondary,
                )
            }
        }
    }
}

private const val TAB_RESULT = 0
private const val TAB_ORIGINAL = 1
private const val COPY_CONFIRMATION_MS = 2_000L
