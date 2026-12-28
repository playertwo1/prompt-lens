package io.github.playertwo1.promptlens.ui.swarm

import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusDirection
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.core.ModeGoal
import io.github.playertwo1.promptlens.core.ModeHorizon
import io.github.playertwo1.promptlens.core.ModeNature
import io.github.playertwo1.promptlens.core.ModeSplit
import io.github.playertwo1.promptlens.core.SliceWarning
import io.github.playertwo1.promptlens.core.SwarmTemplateId
import io.github.playertwo1.promptlens.core.WorkMode
import io.github.playertwo1.promptlens.core.WorkerSlice
import io.github.playertwo1.promptlens.core.sliceWarnings
import io.github.playertwo1.promptlens.ui.components.LensCaption
import io.github.playertwo1.promptlens.ui.components.LensCard
import io.github.playertwo1.promptlens.ui.components.LensFilterChip
import io.github.playertwo1.promptlens.ui.components.LensListRow
import io.github.playertwo1.promptlens.ui.components.LensNote
import io.github.playertwo1.promptlens.ui.components.LensSecondaryButton
import io.github.playertwo1.promptlens.ui.theme.LensTheme

/** "Qual modo usar?": recolhido por padrão, opcional, e nunca troca o modelo sozinho. */
@Composable
internal fun ModeAdvisorPanel(onUseTemplate: (SwarmTemplateId) -> Unit) {
    var open by rememberSaveable { mutableStateOf(false) }
    var split by rememberSaveable { mutableStateOf<ModeSplit?>(null) }
    var nature by rememberSaveable { mutableStateOf<ModeNature?>(null) }
    var horizon by rememberSaveable { mutableStateOf<ModeHorizon?>(null) }
    var goal by rememberSaveable { mutableStateOf<ModeGoal?>(null) }
    val configuration = LocalConfiguration.current
    val lang = remember(configuration) { promptLangTag(configuration) }

    LensListRow(
        headline = stringResource(R.string.swarm_mode_advisor_title),
        supporting = stringResource(if (open) R.string.swarm_refine_hide else R.string.swarm_refine_show),
        onClick = { open = !open },
        horizontalPadding = 0.dp,
        modifier = Modifier.testTag("swarm_mode_advisor"),
    )
    if (!open) return

    ModeQuestion(R.string.swarm_mode_q_split, ModeSplit.entries, split, { it.labelRes }) { split = it }
    ModeQuestion(R.string.swarm_mode_q_nature, ModeNature.entries, nature, { it.labelRes }) { nature = it }
    ModeQuestion(R.string.swarm_mode_q_horizon, ModeHorizon.entries, horizon, { it.labelRes }) { horizon = it }
    if (modeNeedsGoal(split, nature, horizon)) {
        ModeQuestion(R.string.swarm_mode_q_goal, ModeGoal.entries, goal, { it.labelRes }) { goal = it }
    }

    val advice = modeAdviceFor(split, nature, horizon, goal) ?: return
    val template = templateFor(advice.mode)
    LensCard(modifier = Modifier.padding(vertical = 8.dp).testTag("swarm_mode_advice")) {
        Text(
            stringResource(R.string.swarm_mode_recommended, stringResource(advice.mode.labelRes)),
            style = LensTheme.type.action,
            color = LensTheme.colors.text,
        )
        Text(
            advice.reason.text(lang),
            style = LensTheme.type.body,
            color = LensTheme.colors.text,
            modifier = Modifier.padding(top = 4.dp),
        )
        advice.warnings.forEach { LensCaption(it.text(lang), modifier = Modifier.padding(top = 4.dp)) }
        if (template == null) {
            LensCaption(stringResource(R.string.swarm_mode_single_note), modifier = Modifier.padding(top = 4.dp))
        } else {
            LensSecondaryButton(
                text = stringResource(R.string.swarm_mode_use_template),
                onClick = { onUseTemplate(template) },
                modifier = Modifier.padding(top = 8.dp).testTag("swarm_mode_use"),
            )
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun <T : Enum<T>> ModeQuestion(
    @StringRes question: Int,
    options: List<T>,
    selected: T?,
    label: (T) -> Int,
    onSelect: (T) -> Unit,
) {
    Text(
        stringResource(question),
        style = LensTheme.type.body,
        color = LensTheme.colors.text,
        modifier = Modifier.padding(top = 8.dp, bottom = 4.dp),
    )
    FlowRow(
        modifier = Modifier.fillMaxWidth().selectableGroup(),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        options.forEach { option ->
            LensFilterChip(
                label = stringResource(label(option)),
                selected = option == selected,
                onClick = { onSelect(option) },
                modifier = Modifier.testTag("swarm_mode_answer_${option.declaringJavaClass.simpleName}_${option.name}"),
            )
        }
    }
}

/** Avisos sobre a divisão em fatias. São só avisos: copiar continua permitido. */
@Composable
internal fun SliceWarningNotes(slices: List<WorkerSlice>) {
    val owners = slices.map { it.owns.trim() }.filter { it.isNotEmpty() }
    sliceWarnings(owners).forEach { warning ->
        LensNote(
            when (warning) {
                is SliceWarning.SamePath ->
                    stringResource(R.string.swarm_slice_same, owners[warning.first], owners[warning.second])
                is SliceWarning.Nested ->
                    stringResource(R.string.swarm_slice_nested, owners[warning.inner], owners[warning.outer])
                is SliceWarning.TooMany -> stringResource(R.string.swarm_slice_too_many, warning.count)
            },
            modifier = Modifier.padding(bottom = 8.dp).testTag("swarm_slice_warning"),
            borderColor = LensTheme.colors.approval,
        )
    }
}

/** Uma linha recolhida por fatia, com os campos opcionais do contrato do worker. */
@Composable
internal fun WorkerContractRows(slices: List<WorkerSlice>, onChange: (Int, WorkerSlice) -> Unit) {
    slices.forEachIndexed { index, slice ->
        if (slice.owns.isBlank()) return@forEachIndexed
        key(index) {
            var open by rememberSaveable { mutableStateOf(false) }
            LensListRow(
                headline = slice.owns.trim(),
                supporting = stringResource(
                    if (open) R.string.swarm_contract_hide else R.string.swarm_contract_show,
                ),
                onClick = { open = !open },
                horizontalPadding = 0.dp,
                modifier = Modifier.testTag("swarm_contract_$index"),
            )
            if (open) {
                Column {
                    ContractField(index, "name", slice.name, R.string.swarm_contract_name) {
                        onChange(index, slice.copy(name = it))
                    }
                    ContractField(index, "avoid", slice.avoid, R.string.swarm_contract_avoid) {
                        onChange(index, slice.copy(avoid = it))
                    }
                    ContractField(index, "depends", slice.dependsOn, R.string.swarm_contract_depends) {
                        onChange(index, slice.copy(dependsOn = it))
                    }
                    ContractField(index, "done", slice.doneWhen, R.string.swarm_contract_done) {
                        onChange(index, slice.copy(doneWhen = it))
                    }
                    ContractField(index, "returns", slice.returns, R.string.swarm_contract_returns) {
                        onChange(index, slice.copy(returns = it))
                    }
                }
            }
        }
    }
}

@Composable
private fun ContractField(
    index: Int,
    name: String,
    value: String,
    @StringRes label: Int,
    onChange: (String) -> Unit,
) {
    val focusManager = LocalFocusManager.current
    val moveNext = remember(focusManager) {
        KeyboardActions(onNext = { focusManager.moveFocus(FocusDirection.Next) })
    }
    PromptField(
        value = value,
        onChange = onChange,
        label = stringResource(label),
        singleLine = true,
        imeAction = ImeAction.Next,
        keyboardActions = moveNext,
        modifier = Modifier.testTag("swarm_contract_${index}_$name"),
    )
}

private val ModeSplit.labelRes: Int
    get() = when (this) {
        ModeSplit.Independent -> R.string.swarm_mode_split_independent
        ModeSplit.Coupled -> R.string.swarm_mode_split_coupled
        ModeSplit.SideTask -> R.string.swarm_mode_split_side
    }

private val ModeNature.labelRes: Int
    get() = when (this) {
        ModeNature.Routine -> R.string.swarm_mode_nature_routine
        ModeNature.Hard -> R.string.swarm_mode_nature_hard
        ModeNature.Broad -> R.string.swarm_mode_nature_broad
    }

private val ModeHorizon.labelRes: Int
    get() = when (this) {
        ModeHorizon.Minutes -> R.string.swarm_mode_horizon_minutes
        ModeHorizon.Hours -> R.string.swarm_mode_horizon_hours
        ModeHorizon.Days -> R.string.swarm_mode_horizon_days
    }

private val ModeGoal.labelRes: Int
    get() = when (this) {
        ModeGoal.Build -> R.string.swarm_mode_goal_build
        ModeGoal.Investigate -> R.string.swarm_mode_goal_investigate
        ModeGoal.FixTests -> R.string.swarm_mode_goal_tests
    }

private val WorkMode.labelRes: Int
    get() = when (this) {
        WorkMode.SingleAgent -> R.string.swarm_mode_single
        WorkMode.Subagent -> R.string.swarm_tpl_subagents_title
        WorkMode.Boost -> R.string.swarm_tpl_boost_title
        WorkMode.SwarmParallelImpl -> R.string.swarm_tpl_parallel_title
        WorkMode.SwarmInvestigation -> R.string.swarm_tpl_investigation_title
        WorkMode.SwarmTestRepair -> R.string.swarm_tpl_test_repair_title
        WorkMode.Teamwork -> R.string.swarm_tpl_teamwork_title
    }
