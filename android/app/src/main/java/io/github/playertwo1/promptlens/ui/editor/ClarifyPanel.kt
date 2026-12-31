package io.github.playertwo1.promptlens.ui.editor

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.HorizontalDivider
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
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.unit.dp
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.core.ClarifyQuestion
import io.github.playertwo1.promptlens.ui.components.LensCaption
import io.github.playertwo1.promptlens.ui.components.LensIconButton
import io.github.playertwo1.promptlens.ui.components.LensMarkIris
import io.github.playertwo1.promptlens.ui.components.LensPrimaryButton
import io.github.playertwo1.promptlens.ui.components.bladeIsDone
import io.github.playertwo1.promptlens.ui.components.rememberSystemReduceMotion
import io.github.playertwo1.promptlens.ui.theme.LensTheme
import kotlinx.coroutines.flow.collectLatest

/** Posições das perguntas que já têm resposta. */
internal fun answeredSteps(answers: List<String>): Set<Int> = answers.indices.filter { answers[it].isNotBlank() }.toSet()

/**
 * Perguntas antes de melhorar, uma por vez e todas opcionais. Cada resposta acende a sua parte da íris.
 * A tecla de avançar do teclado passa para a próxima pergunta e, na última, envia.
 */
@Composable
internal fun ClarifyPanel(
    questions: List<ClarifyQuestion>,
    answers: List<String>,
    onAnswerChange: (Int, String) -> Unit,
    onSubmit: () -> Unit,
    onSkip: () -> Unit,
) {
    var savedStep by rememberSaveable(questions.map { it.kind.name }) { mutableIntStateOf(0) }
    val step = savedStep.coerceIn(questions.indices)
    val focus = remember { FocusRequester() }
    val view = remember { BringIntoViewRequester() }
    LaunchedEffect(questions) { focus.requestFocus() }
    val keyboard = WindowInsets.ime
    val density = LocalDensity.current
    // A pergunta e os botões ficam à vista juntos, não só o campo, inclusive enquanto o teclado sobe.
    LaunchedEffect(questions, step) {
        snapshotFlow { keyboard.getBottom(density) }.collectLatest { view.bringIntoView() }
    }
    Column(
        modifier = Modifier.fillMaxWidth().bringIntoViewRequester(view).testTag("clarify_panel"),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        ClarifyHeader(step = step, count = questions.size, answered = answeredSteps(answers), onStep = { savedStep = it })
        ClarifyQuestionText(step = step, questions = questions)
        ClarifyAnswer(
            step = step,
            isLast = step == questions.lastIndex,
            description = questions[step].prompt,
            answer = answers.getOrElse(step) { "" },
            onChange = { onAnswerChange(step, it) },
            onNext = { savedStep = step + 1 },
            onDone = onSubmit,
            modifier = Modifier.focusRequester(focus),
        )
        LensPrimaryButton(
            text = stringResource(R.string.clarify_submit),
            onClick = onSubmit,
            modifier = Modifier.padding(top = 4.dp).testTag("clarify_submit"),
            icon = R.drawable.ic_spark,
        )
        TextButton(
            onClick = onSkip,
            modifier = Modifier.align(Alignment.CenterHorizontally).defaultMinSize(minHeight = 48.dp).testTag("clarify_skip"),
        ) {
            Text(text = stringResource(R.string.clarify_skip), style = LensTheme.type.caption, color = LensTheme.colors.textSecondary)
        }
    }
}

@Composable
private fun ClarifyHeader(step: Int, count: Int, answered: Set<Int>, onStep: (Int) -> Unit) {
    Row(
        modifier = Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        LensMarkIris(
            size = 52.dp,
            // Abre um pouco a cada resposta.
            hole = HOLE_START + HOLE_GROWTH * answered.size / count,
            isLit = { bladeIsDone(it, count, answered) },
            modifier = Modifier.padding(end = 4.dp),
        )
        Column(Modifier.weight(1f)) {
            Text(
                text = stringResource(R.string.clarify_title),
                style = LensTheme.type.action,
                color = LensTheme.colors.text,
                modifier = Modifier.semantics { heading() }.testTag("clarify_title"),
            )
            LensCaption(stringResource(R.string.clarify_place, step + 1, count))
        }
        if (count > 1) {
            val round = Modifier.background(LensTheme.colors.surface, CircleShape)
            LensIconButton(
                painter = painterResource(R.drawable.ic_back),
                contentDescription = stringResource(R.string.clarify_previous),
                onClick = { onStep(step - 1) },
                modifier = round.testTag("clarify_previous"),
                enabled = step > 0,
            )
            LensIconButton(
                painter = painterResource(R.drawable.ic_arrow_right),
                contentDescription = stringResource(R.string.clarify_next),
                onClick = { onStep(step + 1) },
                modifier = round.testTag("clarify_next"),
                enabled = step < count - 1,
            )
        }
    }
}

@Composable
private fun ClarifyQuestionText(step: Int, questions: List<ClarifyQuestion>) {
    val reduceMotion = rememberSystemReduceMotion()
    AnimatedContent(
        targetState = step,
        transitionSpec = {
            if (reduceMotion) {
                EnterTransition.None togetherWith ExitTransition.None
            } else {
                val side = if (targetState > initialState) 1 else -1
                (slideInHorizontally { it / SLIDE_PART * side } + fadeIn()) togetherWith
                    (slideOutHorizontally { -it / SLIDE_PART * side } + fadeOut())
            }
        },
        label = "clarify_question",
    ) { shown ->
        Text(
            text = questions[shown.coerceIn(questions.indices)].prompt,
            style = LensTheme.type.title.copy(fontSize = LensTheme.type.appName.fontSize * QUESTION_SCALE, lineHeight = LensTheme.type.editor.lineHeight),
            color = LensTheme.colors.text,
            // Reserva duas linhas: o campo não pula quando a pergunta muda de tamanho.
            minLines = 2,
            modifier = Modifier.fillMaxWidth().semantics { liveRegion = LiveRegionMode.Polite },
        )
    }
}

/** Resposta direto na tela, com a mesma linha de foco do rascunho. O campo é um só, para o teclado não fechar entre perguntas. */
@Composable
private fun ClarifyAnswer(
    step: Int,
    isLast: Boolean,
    description: String,
    answer: String,
    onChange: (String) -> Unit,
    onNext: () -> Unit,
    onDone: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = LensTheme.colors
    val type = LensTheme.type
    var field by remember(step) { mutableStateOf(TextFieldValue(answer, TextRange(answer.length))) }
    var focused by remember { mutableStateOf(false) }
    Column {
        BasicTextField(
            value = field,
            onValueChange = { next ->
                val changed = next.text != field.text
                field = next
                if (changed) onChange(next.text)
            },
            singleLine = true,
            textStyle = type.editor.copy(color = colors.text),
            cursorBrush = SolidColor(colors.accent),
            keyboardOptions = KeyboardOptions(
                capitalization = KeyboardCapitalization.Sentences,
                imeAction = if (isLast) ImeAction.Done else ImeAction.Next,
            ),
            keyboardActions = KeyboardActions(onNext = { onNext() }, onDone = { onDone() }),
            modifier = modifier
                .fillMaxWidth()
                .onFocusChanged { focused = it.isFocused }
                .semantics { contentDescription = description }
                .testTag("clarify_answer_$step"),
            decorationBox = { inner ->
                Box(
                    modifier = Modifier.defaultMinSize(minHeight = 48.dp),
                    contentAlignment = Alignment.CenterStart,
                ) {
                    if (field.text.isEmpty()) {
                        Text(text = stringResource(R.string.clarify_answer_ph), style = type.editor, color = colors.textSecondary)
                    }
                    inner()
                }
            },
        )
        HorizontalDivider(color = if (focused) colors.accent else colors.control)
    }
}

private const val HOLE_START = 0.3f
private const val HOLE_GROWTH = 0.3f
private const val SLIDE_PART = 4
private const val QUESTION_SCALE = 1.15f
