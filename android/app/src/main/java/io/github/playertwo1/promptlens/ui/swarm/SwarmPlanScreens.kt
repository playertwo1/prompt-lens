package io.github.playertwo1.promptlens.ui.swarm

import androidx.activity.compose.BackHandler
import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Checkbox
import androidx.compose.material3.CheckboxDefaults
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AgentModel
import io.github.playertwo1.promptlens.agent.FunctionChoice
import io.github.playertwo1.promptlens.swarm.PlanValidationError
import io.github.playertwo1.promptlens.swarm.ResolvedProjectRoutine
import io.github.playertwo1.promptlens.swarm.RoutineSpec
import io.github.playertwo1.promptlens.swarm.RoutineValidationError
import io.github.playertwo1.promptlens.swarm.RoutineValueType
import io.github.playertwo1.promptlens.swarm.RoutineVariant
import io.github.playertwo1.promptlens.swarm.RoutineVariantUiState
import io.github.playertwo1.promptlens.swarm.SwarmDraft
import io.github.playertwo1.promptlens.swarm.SwarmMode
import io.github.playertwo1.promptlens.swarm.SwarmPlan
import io.github.playertwo1.promptlens.swarm.SwarmRole
import io.github.playertwo1.promptlens.swarm.SwarmSeat
import io.github.playertwo1.promptlens.swarm.SwarmStart
import io.github.playertwo1.promptlens.swarm.SwarmTaskSpec
import io.github.playertwo1.promptlens.swarm.crewPlan
import io.github.playertwo1.promptlens.swarm.deliveries
import io.github.playertwo1.promptlens.swarm.edit
import io.github.playertwo1.promptlens.swarm.estimateCalls
import io.github.playertwo1.promptlens.swarm.isolatedStepRequiredInputs
import io.github.playertwo1.promptlens.swarm.pilotRoutine
import io.github.playertwo1.promptlens.swarm.planMatchesResolvedVariant
import io.github.playertwo1.promptlens.swarm.previewRoutineVariant
import io.github.playertwo1.promptlens.swarm.privacyReviewVariant
import io.github.playertwo1.promptlens.swarm.produces
import io.github.playertwo1.promptlens.swarm.resolveProjectRoutine
import io.github.playertwo1.promptlens.swarm.resolvedRoutinePlan
import io.github.playertwo1.promptlens.swarm.routinePlan
import io.github.playertwo1.promptlens.swarm.routineVariantProjectId
import io.github.playertwo1.promptlens.swarm.routineVariantUiState
import io.github.playertwo1.promptlens.swarm.validatePlan
import io.github.playertwo1.promptlens.swarm.withDelivery
import io.github.playertwo1.promptlens.swarm.withIsolatedRoutineStep
import io.github.playertwo1.promptlens.swarm.withoutDelivery
import io.github.playertwo1.promptlens.ui.components.LensCard
import io.github.playertwo1.promptlens.ui.components.LensChip
import io.github.playertwo1.promptlens.ui.components.LensIconButton
import io.github.playertwo1.promptlens.ui.components.LensListRow
import io.github.playertwo1.promptlens.ui.components.LensNote
import io.github.playertwo1.promptlens.ui.components.LensPrimaryButton
import io.github.playertwo1.promptlens.ui.components.LensSecondaryButton
import io.github.playertwo1.promptlens.ui.components.LensSectionTitle
import io.github.playertwo1.promptlens.ui.components.LensTile
import io.github.playertwo1.promptlens.ui.editor.LensScreenTitle
import io.github.playertwo1.promptlens.ui.project.RowArrow
import io.github.playertwo1.promptlens.ui.project.RowDivider
import io.github.playertwo1.promptlens.ui.theme.LensTheme
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonPrimitive

/** Conta que pode entrar no plano, com os modelos que o provedor confirmou. */
data class SwarmAccount(val ref: AccountRef, val name: String, val models: List<AgentModel>)

private const val MAX_ROUNDS = 5

/** Nome padrão de cada papel, usado em crewPlan e ao acrescentar entrega. */
@Composable
fun rememberCrewTitles(): (SwarmRole, Int) -> String {
    val names = SwarmRole.entries.associateWith { stringResource(it.crewName) }
    return remember(names) { { role, number -> String.format(names.getValue(role), number) } }
}

@get:StringRes
private val SwarmRole.crewName: Int
    get() = when (this) {
        SwarmRole.Worker -> R.string.swarm_plan_name_worker
        SwarmRole.Integrator -> R.string.swarm_plan_name_integrator
        SwarmRole.Verifier -> R.string.swarm_plan_name_verifier
        SwarmRole.Candidate -> R.string.swarm_plan_name_candidate
        SwarmRole.Challenger -> R.string.swarm_plan_name_challenger
        SwarmRole.Executor -> R.string.swarm_plan_name_executor
        SwarmRole.Reviewer -> R.string.swarm_plan_name_reviewer
        SwarmRole.Debater -> R.string.swarm_plan_name_debater
        SwarmRole.Critic -> R.string.swarm_plan_name_critic
        SwarmRole.Arbiter -> R.string.swarm_plan_name_arbiter
    }

/** Escolha do modo (A14). */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun SwarmModeContent(
    draft: SwarmDraft,
    newId: () -> String,
    onEdit: ((SwarmDraft) -> SwarmDraft) -> Unit,
    onDefine: () -> Unit,
    onBack: () -> Unit,
    modifier: Modifier = Modifier,
    variants: List<RoutineVariant> = emptyList(),
) {
    val titles = rememberCrewTitles()
    val plan = draft.plan
    SwarmPage(onBack, modifier) {
        LensScreenTitle(stringResource(R.string.swarm_plan_mode_title))
        FlowRow(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            LensChip(plan.projectName ?: stringResource(R.string.swarm_plan_no_project), icon = R.drawable.ic_nav_folder)
            LensChip(
                label = if (plan.context.isEmpty()) {
                    stringResource(R.string.swarm_plan_no_context)
                } else {
                    stringResource(R.string.swarm_plan_context_count, plan.context.size)
                },
                icon = R.drawable.ic_nav_settings,
            )
        }
        SwarmMode.entries.forEachIndexed { index, mode ->
            if (index > 0) RowDivider()
            LensListRow(
                headline = stringResource(mode.label),
                supporting = stringResource(mode.description),
                leading = { LensTile(mode.icon) },
                trailing = { RowArrow() },
                modifier = Modifier
                    .testTag("swarm_mode_${mode.wireName}")
                    .selectable(selected = plan.routine == null && plan.mode == mode, role = Role.RadioButton) {
                        onEdit { it.withMode(mode, newId, titles) }
                    },
                horizontalPadding = 0.dp,
            )
        }
        LensSectionTitle(stringResource(R.string.swarm_routine_section))
        LensListRow(
            headline = stringResource(R.string.swarm_routine_pilot_title),
            supporting = stringResource(R.string.swarm_routine_pilot_desc),
            leading = { LensTile(R.drawable.ic_check) },
            trailing = { RowArrow() },
            modifier = Modifier
                .testTag("swarm_routine_pilot")
                .selectable(selected = plan.routine != null, role = Role.RadioButton) {
                    onEdit { it.withPilotRoutine(variants) }
                },
            horizontalPadding = 0.dp,
        )
        LensCard(modifier = Modifier.padding(vertical = 16.dp)) {
            Text(
                if (plan.routine != null) {
                    stringResource(R.string.swarm_routine_pilot_title)
                } else {
                    stringResource(R.string.swarm_plan_selected, stringResource(plan.mode.label))
                },
                style = LensTheme.type.action,
                color = LensTheme.colors.text,
            )
            Text(
                stringResource(if (plan.routine != null) R.string.swarm_routine_pilot_explain else plan.mode.explanation),
                style = LensTheme.type.body,
                color = LensTheme.colors.text,
                modifier = Modifier.padding(top = 8.dp),
            )
        }
        LensPrimaryButton(
            text = stringResource(R.string.swarm_plan_define),
            onClick = onDefine,
            icon = R.drawable.ic_arrow_right,
            modifier = Modifier.testTag("swarm_define"),
        )
    }
}

/** Plano editável, com limites, consentimento e início. */
@Composable
fun SwarmPlanContent(
    draft: SwarmDraft,
    accounts: List<SwarmAccount>,
    starting: Boolean,
    refusal: SwarmStart?,
    newId: () -> String,
    onEdit: ((SwarmDraft) -> SwarmDraft) -> Unit,
    onStart: () -> Unit,
    onOpenAccounts: () -> Unit,
    onBack: () -> Unit,
    modifier: Modifier = Modifier,
    variants: List<RoutineVariant> = emptyList(),
    variantsUnreadable: Boolean = false,
    @StringRes variantNoticeRes: Int? = null,
    onApplyVariant: ((RoutineVariant, Int) -> Unit)? = null,
    onUndoVariant: ((String, String, Boolean) -> Unit)? = null,
    onRebuildVariant: ((RoutineSpec) -> Unit)? = null,
) {
    val titles = rememberCrewTitles()
    val plan = draft.plan
    fun editPlan(change: (SwarmPlan) -> SwarmPlan) = onEdit { it.copy(plan = change(it.plan)) }

    // Plano que nasceu sem conta ganha a equipe padrão assim que existir uma.
    LaunchedEffect(plan.tasks.isEmpty(), accounts) {
        if (plan.tasks.isEmpty()) onEdit { it.withFirstCrew(accounts, newId, titles) }
    }

    SwarmPage(onBack, modifier) {
        LensScreenTitle(stringResource(R.string.swarm_plan_title))
        if (draft.leftOut.isNotEmpty()) {
            LensNote(
                stringResource(R.string.swarm_plan_left_out, draft.leftOut.joinToString(", ")),
                borderColor = LensTheme.colors.approval,
            )
        }
        if (accounts.isEmpty()) {
            LensNote(stringResource(R.string.swarm_plan_no_account), borderColor = LensTheme.colors.approval)
            LensSecondaryButton(
                text = stringResource(R.string.swarm_plan_open_accounts),
                onClick = onOpenAccounts,
                modifier = Modifier.padding(top = 8.dp),
            )
        }

        DraftField(
            value = plan.goal,
            onChange = { goal -> editPlan { it.copy(goal = goal) } },
            label = stringResource(R.string.swarm_plan_goal),
            hint = stringResource(R.string.swarm_plan_goal_hint),
            modifier = Modifier.testTag("swarm_goal"),
            minLines = 3,
        )
        DraftField(
            value = plan.criteria.joinToString("\n"),
            onChange = { text -> editPlan { it.copy(criteria = criteriaLines(text)) } },
            label = stringResource(R.string.swarm_plan_criteria),
            hint = stringResource(R.string.swarm_plan_criteria_hint),
            minLines = 2,
        )
        if (plan.mode == SwarmMode.Teamwork) {
            LensSectionTitle(stringResource(R.string.swarm_plan_interview))
            listOf(
                R.string.swarm_plan_question_done to R.string.swarm_plan_prefix_done,
                R.string.swarm_plan_question_keep to R.string.swarm_plan_prefix_keep,
                R.string.swarm_plan_question_check to R.string.swarm_plan_prefix_check,
            ).forEach { (question, prefixRes) ->
                val prefix = stringResource(prefixRes)
                DraftField(
                    value = answerOf(plan.criteria, prefix),
                    onChange = { answer -> editPlan { it.copy(criteria = withAnswer(it.criteria, prefix, answer)) } },
                    label = stringResource(question),
                )
            }
        }

        LensSectionTitle(stringResource(R.string.swarm_plan_tasks))
        plan.routine?.let { routine ->
            if (onApplyVariant != null && onUndoVariant != null) {
                RoutineVariantSection(
                    draft = draft,
                    base = pilotRoutine(),
                    variants = variants,
                    variantsUnreadable = variantsUnreadable,
                    variantNoticeRes = variantNoticeRes,
                    onApplyVariant = onApplyVariant,
                    onUndoVariant = { projectId, isPrivateOnly ->
                        onUndoVariant(routine.spec.id, projectId, isPrivateOnly)
                    },
                    onRebuildVariant = { spec ->
                        if (onRebuildVariant != null) {
                            onRebuildVariant(spec)
                        } else {
                            onEdit { it.withAppliedRoutineSpec(spec) }
                        }
                    },
                )
            }
            routine.isolatedStepId?.let { isolated ->
                LensNote(
                    stringResource(R.string.swarm_routine_isolated_note, isolated),
                    Modifier.padding(bottom = 8.dp),
                    LensTheme.colors.accent,
                )
                LensSecondaryButton(
                    text = stringResource(R.string.swarm_routine_run_full),
                    onClick = { editPlan { it.withIsolatedRoutineStep(null) } },
                    modifier = Modifier.padding(bottom = 8.dp).testTag("swarm_routine_full"),
                )
                val requiredInputs = isolatedStepRequiredInputs(routine)
                if (requiredInputs.isNotEmpty()) {
                    LensSectionTitle(stringResource(R.string.swarm_routine_isolated_inputs_title))
                    requiredInputs.forEach { (field, type) ->
                        key("isolated_input_$field") {
                            DraftField(
                                value = formatRoutineInput(routine.inputValues[field], type),
                                onChange = { text ->
                                    editPlan { p ->
                                        val r = p.routine ?: return@editPlan p
                                        val next = r.inputValues.toMutableMap()
                                        val parsed = parseRoutineInputDraft(text, type)
                                        if (parsed == null) next.remove(field) else next[field] = parsed
                                        p.copy(routine = r.copy(inputValues = next))
                                    }
                                },
                                label = field,
                                hint = if (type == RoutineValueType.Lista) {
                                    stringResource(R.string.swarm_routine_isolated_list_hint)
                                } else {
                                    null
                                },
                                minLines = if (type == RoutineValueType.Lista) 2 else 1,
                                modifier = Modifier.testTag("swarm_routine_input_$field"),
                            )
                        }
                    }
                }
            }
        }
        val producers = plan.tasks.filter { it.role.produces }
        plan.tasks.forEach { task ->
            key(task.id) {
                TaskCard(plan, task, accounts, ::editPlan)
            }
        }
        if (plan.routine == null && producers.isNotEmpty() && producers.size < plan.mode.deliveries().last) {
            LensSecondaryButton(
                text = stringResource(R.string.swarm_plan_add),
                onClick = {
                    val id = newId()
                    editPlan { it.addDelivery(id, titles) }
                },
                icon = R.drawable.ic_plus,
                modifier = Modifier.padding(top = 8.dp),
            )
        }

        Limits(plan, ::editPlan)

        if (plan.context.isNotEmpty()) {
            LensSectionTitle(stringResource(R.string.swarm_plan_context))
            if (plan.routine != null) {
                LensNote(
                    stringResource(R.string.swarm_routine_sources_ignored),
                    Modifier.padding(bottom = 8.dp).testTag("swarm_routine_sources_ignored"),
                    LensTheme.colors.approval,
                )
            }
            plan.context.forEach { item ->
                LensListRow(
                    headline = item.name,
                    trailing = {
                        LensIconButton(
                            painter = painterResource(R.drawable.ic_close),
                            contentDescription = stringResource(R.string.swarm_plan_context_remove, item.name),
                            onClick = { editPlan { p -> p.copy(context = p.context.filterNot { it.id == item.id }) } },
                        )
                    },
                    horizontalPadding = 0.dp,
                )
            }
        }

        val transfers = draft.transfers()
        if (transfers.isNotEmpty()) {
            val names = transfers.map { ref ->
                accounts.firstOrNull { it.ref == ref }?.name
                    ?: plan.tasks.firstOrNull { it.account == ref }?.accountName?.ifBlank { null }
                    ?: ref.accountId
            }
            CheckRow(
                text = stringResource(R.string.swarm_plan_consent, names.joinToString(", ")),
                checked = !draft.needsConsent(),
                onChange = { accepted -> onEdit { it.copy(consented = if (accepted) it.transfers() else emptySet()) } },
                modifier = Modifier.padding(top = 12.dp).testTag("swarm_consent"),
            )
        }

        val estimate = estimateCalls(plan)
        Text(
            pluralStringResource(R.plurals.swarm_plan_estimate, minOf(estimate, plan.budget.maxCalls), minOf(estimate, plan.budget.maxCalls)) +
                " " + stringResource(R.string.swarm_plan_usage),
            style = LensTheme.type.caption,
            color = LensTheme.colors.textSecondary,
            modifier = Modifier.padding(vertical = 12.dp),
        )
        if (plan.budget.maxCalls < estimate) {
            LensNote(stringResource(R.string.swarm_plan_limit_low), Modifier.padding(bottom = 8.dp), LensTheme.colors.approval)
        }

        val (variantConflict, variantOutdated) = plan.routine
            ?.takeIf { it.isolatedStepId == null }
            ?.let { r ->
                when (val resolved = resolveProjectRoutine(pilotRoutine(), variants, routineVariantProjectId(plan), r.subroutines)) {
                    is ResolvedProjectRoutine.Conflict -> true to false
                    is ResolvedProjectRoutine.WithVariant -> {
                        val outdated = !planMatchesResolvedVariant(plan, resolved.spec, r.subroutines)
                        r.variantConflict to outdated
                    }
                    is ResolvedProjectRoutine.Base -> r.variantConflict to false
                }
            } ?: (false to false)

        val errors = validatePlan(plan)
        val missing = if (accounts.isEmpty()) emptyList() else missingSeat(plan, accounts)
        val messages = buildList {
            errors.map { it.message }.distinct().forEach { add(stringResource(it)) }
            if (variantConflict && R.string.swarm_routine_err_variant_conflict !in errors.map { it.message }) {
                add(stringResource(R.string.swarm_routine_err_variant_conflict))
            }
            if (variantOutdated) {
                add(stringResource(R.string.swarm_plan_refused_variant_outdated))
            }
            missing.forEach { add(stringResource(R.string.swarm_plan_error_seat, it.title)) }
            refusal?.let { add(stringResource(it.message)) }
        }
        messages.forEach { LensNote(it, Modifier.padding(bottom = 8.dp), LensTheme.colors.error) }

        LensPrimaryButton(
            text = stringResource(if (starting) R.string.swarm_plan_starting else R.string.swarm_plan_start),
            onClick = onStart,
            enabled = !variantConflict && !variantOutdated && canStart(draft, accounts, starting),
            modifier = Modifier.testTag("swarm_start"),
        )
    }
}

/**
 * Página das duas telas. Dentro de uma moldura que já rola (altura sem limite) só empilha; com altura
 * limitada, rola e sobe com o teclado.
 */
@Composable
private fun SwarmPage(onBack: () -> Unit, modifier: Modifier, content: @Composable ColumnScope.() -> Unit) {
    BackHandler(onBack = onBack)
    BoxWithConstraints(modifier) {
        val own = if (constraints.hasBoundedHeight) {
            Modifier.fillMaxSize().verticalScroll(rememberScrollState()).imePadding()
                .padding(start = 20.dp, end = 20.dp, bottom = 14.dp)
        } else {
            Modifier.fillMaxWidth()
        }
        Column(modifier = own, content = content)
    }
}

@Composable
private fun TaskCard(
    plan: SwarmPlan,
    task: SwarmTaskSpec,
    accounts: List<SwarmAccount>,
    editPlan: ((SwarmPlan) -> SwarmPlan) -> Unit,
) {
    var picking by remember { mutableStateOf(false) }
    val producers = plan.tasks.filter { it.role.produces }
    LensCard(modifier = Modifier.padding(bottom = 8.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(
                stringResource(task.role.label),
                style = LensTheme.type.action,
                color = LensTheme.colors.text,
                modifier = Modifier.weight(1f),
            )
            if (plan.routine == null && task.role.produces && producers.size > plan.mode.deliveries().first) {
                LensIconButton(
                    painter = painterResource(R.drawable.ic_trash),
                    contentDescription = stringResource(R.string.swarm_plan_remove, task.title),
                    onClick = { editPlan { it.withoutDelivery(task.id).reestimated() } },
                )
            }
        }
        DraftField(
            value = task.title,
            onChange = { title -> editPlan { p -> p.edit(task.id) { it.copy(title = title) } } },
            label = stringResource(R.string.swarm_plan_task_title),
        )
        DraftField(
            value = task.instructions,
            onChange = { text -> editPlan { p -> p.edit(task.id) { it.copy(instructions = text) } } },
            label = stringResource(R.string.swarm_plan_task_instructions),
            minLines = 2,
        )

        val account = accounts.firstOrNull { it.ref == task.account }
        val model = account?.models?.firstOrNull { it.id == task.modelId }
        LensListRow(
            headline = if (hasSeat(task, accounts)) {
                model?.name ?: task.modelName.ifBlank { task.modelId }
            } else {
                stringResource(R.string.swarm_plan_task_no_seat)
            },
            supporting = listOfNotNull(stringResource(R.string.swarm_plan_task_pick), account?.name).joinToString(" · "),
            trailing = { RowArrow() },
            onClick = if (accounts.isEmpty()) null else ({ picking = !picking }),
            horizontalPadding = 0.dp,
        )
        if (picking) {
            accounts.forEach { option ->
                option.models.forEach { choice ->
                    val selected = option.ref == task.account && choice.id == task.modelId
                    LensListRow(
                        headline = choice.name,
                        supporting = option.name,
                        trailing = if (selected) ({ LensTile(R.drawable.ic_check) }) else null,
                        modifier = Modifier.selectable(selected = selected, role = Role.RadioButton) {
                            picking = false
                            editPlan { p -> p.edit(task.id) { it.seated(option, choice) } }
                        },
                        horizontalPadding = 0.dp,
                    )
                }
            }
        }
        if (plan.tasks.any { it.account != task.account || it.modelId != task.modelId } && hasSeat(task, accounts)) {
            LensSecondaryButton(
                text = stringResource(R.string.swarm_plan_use_all),
                onClick = { editPlan { it.seatAll(task.id) } },
            )
        }

        if (plan.routine != null && plan.routine.isolatedStepId == null) {
            LensSecondaryButton(
                text = stringResource(R.string.swarm_routine_run_isolated),
                onClick = { editPlan { it.withIsolatedRoutineStep(task.id) } },
                modifier = Modifier.padding(top = 8.dp).testTag("swarm_isolate_${task.id}"),
            )
        }

        if (plan.routine == null && plan.mode == SwarmMode.Parallel && task.role.produces) {
            Text(
                stringResource(R.string.swarm_plan_after),
                style = LensTheme.type.caption,
                color = LensTheme.colors.textSecondary,
                modifier = Modifier.padding(top = 8.dp),
            )
            producers.filter { it.id != task.id }.forEach { other ->
                CheckRow(
                    text = other.title,
                    checked = other.id in task.dependsOn,
                    onChange = { on ->
                        editPlan { p ->
                            p.edit(task.id) { it.copy(dependsOn = if (on) it.dependsOn + other.id else it.dependsOn - other.id) }
                        }
                    },
                )
            }
        }
    }
}

@Composable
private fun Limits(plan: SwarmPlan, editPlan: ((SwarmPlan) -> SwarmPlan) -> Unit) {
    LensSectionTitle(stringResource(R.string.swarm_plan_limits))
    val budget = plan.budget
    Stepper(R.string.swarm_plan_max_calls, budget.maxCalls, estimateCalls(plan)) { value ->
        editPlan { it.copy(budget = it.budget.copy(maxCalls = value)) }
    }
    Stepper(R.string.swarm_plan_max_concurrency, budget.maxConcurrency, plan.tasks.size) { value ->
        editPlan { it.copy(budget = it.budget.copy(maxConcurrency = value)) }
    }
    // Só nestes modos a rodada muda o número de chamadas.
    if (plan.mode == SwarmMode.Boost || plan.mode == SwarmMode.Teamwork) {
        Stepper(R.string.swarm_plan_max_rounds, budget.maxIterations, MAX_ROUNDS) { value ->
            editPlan { it.copy(budget = it.budget.copy(maxIterations = value)).reestimated() }
        }
    }
}

@Composable
private fun Stepper(@StringRes labelRes: Int, value: Int, max: Int, onChange: (Int) -> Unit) {
    val label = stringResource(labelRes)
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Text(label, style = LensTheme.type.body, color = LensTheme.colors.text, modifier = Modifier.weight(1f))
        LensIconButton(
            painter = painterResource(R.drawable.ic_minus),
            contentDescription = stringResource(R.string.swarm_plan_decrease, label),
            onClick = { onChange(value - 1) },
            enabled = value > 1,
        )
        Text(
            text = "$value",
            style = LensTheme.type.action,
            color = LensTheme.colors.text,
            modifier = Modifier.semantics {
                contentDescription = "$label: $value"
                liveRegion = LiveRegionMode.Polite
            },
        )
        LensIconButton(
            painter = painterResource(R.drawable.ic_plus),
            contentDescription = stringResource(R.string.swarm_plan_increase, label),
            onClick = { onChange(value + 1) },
            enabled = value < max,
        )
    }
}

@Composable
private fun CheckRow(text: String, checked: Boolean, onChange: (Boolean) -> Unit, modifier: Modifier = Modifier) {
    val colors = LensTheme.colors
    Row(
        modifier = modifier
            .fillMaxWidth()
            .defaultMinSize(minHeight = 48.dp)
            .toggleable(value = checked, role = Role.Checkbox, onValueChange = onChange),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Checkbox(
            checked = checked,
            onCheckedChange = null,
            colors = CheckboxDefaults.colors(checkedColor = colors.accent, checkmarkColor = colors.onAccent),
        )
        Text(text, style = LensTheme.type.body, color = colors.text, modifier = Modifier.weight(1f))
    }
}

/**
 * Campo que guarda o que está sendo digitado enquanto tem foco: o valor volta do StateFlow com atraso e
 * não pode mover o cursor nem apagar letras.
 */
@Composable
private fun DraftField(
    value: String,
    onChange: (String) -> Unit,
    label: String,
    modifier: Modifier = Modifier,
    hint: String? = null,
    minLines: Int = 1,
) {
    val colors = LensTheme.colors
    var typed by remember { mutableStateOf<String?>(null) }
    OutlinedTextField(
        value = typed ?: value,
        onValueChange = {
            typed = it
            onChange(it)
        },
        modifier = modifier.fillMaxWidth().padding(bottom = 8.dp).onFocusChanged { if (!it.isFocused) typed = null },
        label = { Text(label) },
        placeholder = hint?.let { { Text(it, style = LensTheme.type.body, color = colors.textSecondary) } },
        textStyle = LensTheme.type.body,
        minLines = minLines,
        keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences),
        shape = LensTheme.shapes.control,
        colors = OutlinedTextFieldDefaults.colors(
            focusedTextColor = colors.text,
            unfocusedTextColor = colors.text,
            focusedBorderColor = colors.accent,
            unfocusedBorderColor = colors.divider,
            focusedLabelColor = colors.accent,
            unfocusedLabelColor = colors.textSecondary,
            cursorColor = colors.accent,
        ),
    )
}

@get:StringRes
private val SwarmMode.description: Int
    get() = when (this) {
        SwarmMode.Parallel -> R.string.swarm_plan_desc_parallel
        SwarmMode.Boost -> R.string.swarm_plan_desc_boost
        SwarmMode.Teamwork -> R.string.swarm_plan_desc_teamwork
        SwarmMode.Debate -> R.string.swarm_plan_desc_debate
    }

@get:StringRes
private val SwarmMode.explanation: Int
    get() = when (this) {
        SwarmMode.Parallel -> R.string.swarm_plan_explain_parallel
        SwarmMode.Boost -> R.string.swarm_plan_explain_boost
        SwarmMode.Teamwork -> R.string.swarm_plan_explain_teamwork
        SwarmMode.Debate -> R.string.swarm_plan_explain_debate
    }

@get:StringRes
private val PlanValidationError.message: Int
    get() = when (this) {
        PlanValidationError.EmptyGoal -> R.string.swarm_plan_error_goal
        PlanValidationError.EmptyTasks -> R.string.swarm_plan_error_tasks
        is PlanValidationError.InvalidBudgetLimit -> R.string.swarm_plan_error_limits
        is PlanValidationError.DependencyCycle, is PlanValidationError.SelfDependency -> R.string.swarm_plan_error_cycle
        is PlanValidationError.TeamworkSameRole, is PlanValidationError.TeamworkMissingReviewer ->
            R.string.swarm_plan_error_reviewer
        PlanValidationError.EmptyId, PlanValidationError.InvalidVersion, is PlanValidationError.EmptyTaskId,
        is PlanValidationError.DuplicateTaskId, is PlanValidationError.MissingDependency,
        -> R.string.swarm_plan_error_plan
        is PlanValidationError.RoutineInvalid -> when (error) {
            is RoutineValidationError.RoutineCycle, is RoutineValidationError.StepCycle -> R.string.swarm_routine_err_cycle
            is RoutineValidationError.TypeMismatch -> R.string.swarm_routine_err_type
            is RoutineValidationError.UnknownSkill -> R.string.swarm_routine_err_unknown_skill
            is RoutineValidationError.MissingRequiredInput -> R.string.swarm_routine_err_required_input
            is RoutineValidationError.MissingIsolatedInput -> R.string.swarm_routine_err_isolated_input
            RoutineValidationError.VariantConflict -> R.string.swarm_routine_err_variant_conflict
            is RoutineValidationError.MissingRoutine,
            is RoutineValidationError.MissingStepDependency,
            is RoutineValidationError.MissingInputReference,
            is RoutineValidationError.MissingIsolatedStep,
            -> R.string.swarm_routine_err_ref
            is RoutineValidationError.MaxDepthExceeded -> R.string.swarm_routine_err_depth
            is RoutineValidationError.BudgetExceeded -> R.string.swarm_routine_err_budget
            else -> R.string.swarm_routine_err_invalid
        }
    }

@get:StringRes
private val SwarmStart.message: Int
    get() = when (this) {
        SwarmStart.InvalidPlan -> R.string.swarm_plan_refused_plan
        SwarmStart.NeedsConsent -> R.string.swarm_plan_refused_consent
        SwarmStart.AccountUnavailable -> R.string.swarm_plan_refused_account
        SwarmStart.SourceBlocked -> R.string.swarm_plan_refused_source
        SwarmStart.MaskFailed -> R.string.swarm_plan_refused_mask
        SwarmStart.VariantConflict -> R.string.swarm_plan_refused_variant_conflict
        SwarmStart.VariantOutdated -> R.string.swarm_plan_refused_variant_outdated
    }

// Regras das telas sem Compose, cobertas por SwarmPlanLogicTest.

/** Troca de modo com a conta e o modelo atuais. Objetivo, critérios e contexto ficam. */
internal fun SwarmDraft.withMode(mode: SwarmMode, newId: () -> String, titles: (SwarmRole, Int) -> String): SwarmDraft {
    if (mode == plan.mode && plan.routine == null) return this
    val base = plan.copy(routine = null)
    val current = plan.tasks.firstOrNull() ?: return copy(plan = base.copy(mode = mode))
    val seat = SwarmSeat(current.account, current.modelId, current.accountName, current.modelName)
    return copy(plan = crewPlan(base, mode, seat, newId, titles))
}

/** Seleciona a rotina piloto já resolvida para o projeto atual mantendo conta, modelo e objetivo. */
internal fun SwarmDraft.withPilotRoutine(
    variants: List<RoutineVariant> = emptyList(),
    base: RoutineSpec = pilotRoutine(),
): SwarmDraft {
    val current = plan.tasks.firstOrNull()
    val seat = if (current != null) {
        SwarmSeat(current.account, current.modelId, current.accountName, current.modelName)
    } else {
        SwarmSeat(AccountRef("", ""), "")
    }
    val next = resolvedRoutinePlan(plan, base, variants, seat)
    return copy(plan = if (current == null) next.copy(tasks = emptyList()) else next)
}

/** Aplica uma [RoutineSpec] ao plano atual preservando assento, sub-rotinas e entradas preenchidas. */
internal fun SwarmDraft.withAppliedRoutineSpec(spec: RoutineSpec): SwarmDraft {
    val current = plan.tasks.firstOrNull()
    val seat = if (current != null) {
        SwarmSeat(current.account, current.modelId, current.accountName, current.modelName)
    } else {
        SwarmSeat(AccountRef("", ""), "")
    }
    val subs = plan.routine?.subroutines.orEmpty()
    val vals = plan.routine?.inputValues.orEmpty()
    val next = routinePlan(plan, spec, seat, subs, vals, null)
    return copy(plan = if (current == null) next.copy(tasks = emptyList()) else next)
}

/**
 * Papéis do primeiro plano a partir da escolha guardada. Conta ou modelo que saiu do ar continua no plano,
 * que então pede outro: trocar sozinho esconderia a substituição.
 */
internal fun seatOf(choice: FunctionChoice, accounts: List<SwarmAccount>): SwarmSeat? {
    val ref = choice.account ?: return null
    val account = accounts.firstOrNull { it.ref == ref }
    val model = account?.models?.firstOrNull { choice.modelId == null || it.id == choice.modelId }
    return SwarmSeat(ref, model?.id ?: choice.modelId.orEmpty(), account?.name.orEmpty(), model?.name.orEmpty())
}

internal fun SwarmDraft.withFirstCrew(
    accounts: List<SwarmAccount>,
    newId: () -> String,
    titles: (SwarmRole, Int) -> String,
): SwarmDraft {
    val account = accounts.firstOrNull { it.models.isNotEmpty() } ?: return this
    if (plan.tasks.isNotEmpty()) return this
    val model = account.models.first()
    val seat = SwarmSeat(account.ref, model.id, account.name, model.name)
    val next = plan.routine?.let { routine ->
        routinePlan(
            base = plan,
            spec = routine.spec,
            seat = seat,
            subroutines = routine.subroutines,
            inputValues = routine.inputValues,
            isolatedStepId = routine.isolatedStepId,
            variantConflict = routine.variantConflict,
        )
    } ?: crewPlan(plan, plan.mode, seat, newId, titles)
    return copy(plan = next)
}

internal fun SwarmPlan.reestimated(): SwarmPlan = copy(budget = budget.copy(maxCalls = estimateCalls(this)))

/** Entrega nova com o primeiro número de nome que ainda não está em uso. */
internal fun SwarmPlan.addDelivery(id: String, titles: (SwarmRole, Int) -> String): SwarmPlan {
    val role = tasks.lastOrNull { it.role.produces }?.role ?: return this
    val used = tasks.mapTo(HashSet()) { it.title }
    val number = (1..tasks.size + 1).firstOrNull { titles(role, it) !in used } ?: (tasks.size + 1)
    val added = withDelivery(id, titles(role, number))
    return if (added === this) this else added.reestimated()
}

internal fun SwarmTaskSpec.seated(account: SwarmAccount, model: AgentModel): SwarmTaskSpec = copy(account = account.ref, accountName = account.name, modelId = model.id, modelName = model.name, effort = null)

/** Copia a conta e o modelo de uma tarefa para todas. */
internal fun SwarmPlan.seatAll(fromId: String): SwarmPlan {
    val from = tasks.firstOrNull { it.id == fromId } ?: return this
    return copy(
        tasks = tasks.map {
            it.copy(
                account = from.account,
                accountName = from.accountName,
                modelId = from.modelId,
                modelName = from.modelName,
                effort = from.effort,
            )
        },
    )
}

/** Só vale conta recebida e modelo que o provedor confirmou para ela. */
internal fun hasSeat(task: SwarmTaskSpec, accounts: List<SwarmAccount>): Boolean = accounts.any { account -> account.ref == task.account && account.models.any { it.id == task.modelId } }

internal fun missingSeat(plan: SwarmPlan, accounts: List<SwarmAccount>): List<SwarmTaskSpec> = plan.tasks.filterNot { hasSeat(it, accounts) }

internal fun canStart(draft: SwarmDraft, accounts: List<SwarmAccount>, starting: Boolean): Boolean = !starting &&
    !draft.needsConsent() &&
    validatePlan(draft.plan).isEmpty() &&
    accounts.isNotEmpty() &&
    missingSeat(draft.plan, accounts).isEmpty()

/** Seção da variante de rotina por projeto (S18): oferta, prévia comparativa, conflito e Desfazer. */
@Composable
private fun RoutineVariantSection(
    draft: SwarmDraft,
    base: RoutineSpec,
    variants: List<RoutineVariant>,
    variantsUnreadable: Boolean,
    @StringRes variantNoticeRes: Int?,
    onApplyVariant: (RoutineVariant, Int) -> Unit,
    onUndoVariant: (String, Boolean) -> Unit,
    onRebuildVariant: (RoutineSpec) -> Unit,
) {
    val plan = draft.plan
    val uiState = routineVariantUiState(plan, base, variants, variantsUnreadable)
    if (uiState is RoutineVariantUiState.Unavailable) return

    val projectKey = routineVariantProjectId(plan).orEmpty()
    var previewing by remember(projectKey, uiState) { mutableStateOf(false) }
    val defaultOwner = plan.tasks.firstOrNull()?.let {
        listOf(it.accountName, it.modelName.ifBlank { it.modelId }).filter { s -> s.isNotBlank() }.joinToString(" · ")
    }.orEmpty().ifBlank { "-" }

    LensSectionTitle(stringResource(R.string.swarm_variant_section))
    variantNoticeRes
        ?.takeUnless { it == R.string.swarm_variant_unreadable && uiState is RoutineVariantUiState.Unreadable }
        ?.let { noticeRes ->
            LensNote(
                stringResource(noticeRes),
                Modifier.padding(bottom = 8.dp).testTag("swarm_variant_notice"),
                LensTheme.colors.error,
            )
        }
    when (uiState) {
        RoutineVariantUiState.Unavailable -> return
        RoutineVariantUiState.Unreadable -> {
            LensNote(
                stringResource(R.string.swarm_variant_unreadable),
                Modifier.padding(bottom = 8.dp).testTag("swarm_variant_unreadable"),
                LensTheme.colors.error,
            )
        }
        is RoutineVariantUiState.Conflict -> {
            LensNote(
                stringResource(R.string.swarm_variant_conflict_note),
                Modifier.padding(bottom = 8.dp).testTag("swarm_variant_conflict"),
                LensTheme.colors.error,
            )
            uiState.lastValid?.let { last ->
                LensNote(
                    stringResource(R.string.swarm_variant_last_valid, last.steps.joinToString(" → ") { it.id }),
                    Modifier.padding(bottom = 8.dp),
                    LensTheme.colors.accent,
                )
            }
            LensSecondaryButton(
                text = stringResource(R.string.swarm_variant_undo),
                onClick = { onUndoVariant(projectKey, false) },
                modifier = Modifier.padding(bottom = 8.dp).testTag("swarm_variant_undo"),
            )
        }
        is RoutineVariantUiState.Active -> {
            LensNote(
                stringResource(R.string.swarm_variant_active_note, plan.projectName ?: projectKey),
                Modifier.padding(bottom = 8.dp),
                LensTheme.colors.accent,
            )
            if (uiState.isPrivateOnly) {
                LensNote(
                    stringResource(R.string.swarm_variant_private_note),
                    Modifier.padding(bottom = 8.dp),
                    LensTheme.colors.approval,
                )
            }
            LensSecondaryButton(
                text = stringResource(R.string.swarm_variant_undo),
                onClick = { onUndoVariant(projectKey, uiState.isPrivateOnly) },
                modifier = Modifier.padding(bottom = 8.dp).testTag("swarm_variant_undo"),
            )
        }
        is RoutineVariantUiState.Outdated -> {
            LensNote(
                stringResource(R.string.swarm_variant_outdated_note),
                Modifier.padding(bottom = 8.dp).testTag("swarm_variant_outdated"),
                LensTheme.colors.approval,
            )
            Row(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                modifier = Modifier.padding(bottom = 8.dp),
            ) {
                LensSecondaryButton(
                    text = stringResource(R.string.swarm_variant_rebuild),
                    onClick = { onRebuildVariant(uiState.spec) },
                    modifier = Modifier.weight(1f).testTag("swarm_variant_rebuild"),
                )
                LensSecondaryButton(
                    text = stringResource(R.string.swarm_variant_undo),
                    onClick = { onUndoVariant(projectKey, false) },
                    modifier = Modifier.weight(1f).testTag("swarm_variant_undo"),
                )
            }
        }
        RoutineVariantUiState.Offer -> {
            if (!previewing) {
                LensSecondaryButton(
                    text = stringResource(R.string.swarm_variant_privacy_offer),
                    onClick = { previewing = true },
                    modifier = Modifier.padding(bottom = 8.dp).testTag("swarm_variant_offer"),
                )
            } else {
                val candidate = privacyReviewVariant(base, projectKey)
                val preview = previewRoutineVariant(
                    base = base,
                    variant = candidate,
                    ownerOf = { stepId ->
                        plan.tasks.firstOrNull { it.id.endsWith("/$stepId") }?.let {
                            listOf(it.accountName, it.modelName.ifBlank { it.modelId }).filter { s -> s.isNotBlank() }.joinToString(" · ")
                        }.orEmpty().ifBlank { defaultOwner }
                    },
                )
                if (preview != null) {
                    LensCard(modifier = Modifier.padding(bottom = 8.dp).testTag("swarm_variant_preview")) {
                        Text(
                            stringResource(R.string.swarm_variant_preview_title),
                            style = LensTheme.type.action,
                            color = LensTheme.colors.text,
                        )
                        Text(
                            stringResource(R.string.swarm_variant_order_before, preview.beforeOrder.joinToString(" → ")),
                            style = LensTheme.type.body,
                            color = LensTheme.colors.textSecondary,
                            modifier = Modifier.padding(top = 6.dp),
                        )
                        Text(
                            stringResource(R.string.swarm_variant_order_after, preview.afterOrder.joinToString(" → ")),
                            style = LensTheme.type.body,
                            color = LensTheme.colors.text,
                        )
                        Text(
                            stringResource(R.string.swarm_variant_cost_compare, preview.beforeCalls, preview.afterCalls),
                            style = LensTheme.type.body,
                            color = LensTheme.colors.text,
                            modifier = Modifier.padding(top = 4.dp),
                        )
                        Text(
                            stringResource(
                                R.string.swarm_variant_owners_before,
                                preview.beforeOwners.joinToString(", ") { "${it.first} (${it.second})" },
                            ),
                            style = LensTheme.type.caption,
                            color = LensTheme.colors.textSecondary,
                            modifier = Modifier.padding(top = 4.dp),
                        )
                        Text(
                            stringResource(
                                R.string.swarm_variant_owners_after,
                                preview.afterOwners.joinToString(", ") { "${it.first} (${it.second})" },
                            ),
                            style = LensTheme.type.caption,
                            color = LensTheme.colors.text,
                        )
                        if (draft.isPrivate) {
                            LensNote(
                                stringResource(R.string.swarm_variant_private_note),
                                Modifier.padding(top = 6.dp),
                                LensTheme.colors.approval,
                            )
                        }
                        Row(
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            modifier = Modifier.padding(top = 8.dp),
                        ) {
                            LensPrimaryButton(
                                text = stringResource(R.string.swarm_variant_apply),
                                onClick = {
                                    previewing = false
                                    onApplyVariant(candidate, preview.afterCalls)
                                },
                                modifier = Modifier.weight(1f).testTag("swarm_variant_apply"),
                            )
                            LensSecondaryButton(
                                text = stringResource(R.string.swarm_variant_cancel),
                                onClick = { previewing = false },
                                modifier = Modifier.weight(1f),
                            )
                        }
                    }
                }
            }
        }
    }
}

/** Formata um valor de `inputValues` para edição no campo da etapa isolada. */
internal fun formatRoutineInput(value: JsonElement?, type: RoutineValueType): String = when (type) {
    RoutineValueType.Lista -> (value as? JsonArray)?.mapNotNull { (it as? JsonPrimitive)?.content }?.joinToString("\n").orEmpty()
    RoutineValueType.Texto, RoutineValueType.Veredito -> (value as? JsonPrimitive)?.content.orEmpty()
}

/** Converte o texto digitado em valor tipado para `inputValues` (lista = um item por linha). */
internal fun parseRoutineInputDraft(text: String, type: RoutineValueType): JsonElement? = when (type) {
    RoutineValueType.Lista -> {
        val items = text.split("\n").map { it.trim() }.filter { it.isNotEmpty() }
        if (items.isEmpty()) null else JsonArray(items.map { JsonPrimitive(it) })
    }
    RoutineValueType.Texto -> text.trim().takeIf { it.isNotEmpty() }?.let { JsonPrimitive(it) }
    RoutineValueType.Veredito -> text.trim().lowercase().takeIf { it.isNotEmpty() }?.let { JsonPrimitive(it) }
}

/** Linhas vazias ficam durante a digitação; o envio já as descarta. */
internal fun criteriaLines(text: String): List<String> = if (text.isEmpty()) emptyList() else text.split("\n")

/** A resposta da entrevista é o critério que começa com [prefix]. */
internal fun answerOf(criteria: List<String>, prefix: String): String = criteria.firstOrNull { it.startsWith(prefix) }?.removePrefix(prefix).orEmpty()

internal fun withAnswer(criteria: List<String>, prefix: String, answer: String): List<String> {
    val line = prefix + answer.replace('\n', ' ')
    val index = criteria.indexOfFirst { it.startsWith(prefix) }
    return when {
        answer.isBlank() -> criteria.filterIndexed { i, _ -> i != index }
        index < 0 -> criteria.filter { it.isNotBlank() } + line
        else -> criteria.mapIndexed { i, old -> if (i == index) line else old }
    }
}
