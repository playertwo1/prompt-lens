package io.github.playertwo1.promptlens.ui.skills

import android.content.Intent
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.RadioButton
import androidx.compose.material3.RadioButtonDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.agent.AgentRole
import io.github.playertwo1.promptlens.agent.ChatSession
import io.github.playertwo1.promptlens.agent.MessageState
import io.github.playertwo1.promptlens.agent.SendOutcome
import io.github.playertwo1.promptlens.agent.SessionStore
import io.github.playertwo1.promptlens.agent.canResend
import io.github.playertwo1.promptlens.skills.AssessmentVerdict
import io.github.playertwo1.promptlens.skills.BugInvestigation
import io.github.playertwo1.promptlens.skills.BuiltInSkills
import io.github.playertwo1.promptlens.skills.Decision
import io.github.playertwo1.promptlens.skills.DecisionOption
import io.github.playertwo1.promptlens.skills.DecisionStatus
import io.github.playertwo1.promptlens.skills.DiffKind
import io.github.playertwo1.promptlens.skills.FindingKind
import io.github.playertwo1.promptlens.skills.FindingStatus
import io.github.playertwo1.promptlens.skills.IdeaAssessment
import io.github.playertwo1.promptlens.skills.Interview
import io.github.playertwo1.promptlens.skills.InterviewExportLabels
import io.github.playertwo1.promptlens.skills.InterviewStatus
import io.github.playertwo1.promptlens.skills.QualityFinding
import io.github.playertwo1.promptlens.skills.RegressionProof
import io.github.playertwo1.promptlens.skills.SkillProtocol
import io.github.playertwo1.promptlens.skills.SkillResolution
import io.github.playertwo1.promptlens.skills.bugFixPrompt
import io.github.playertwo1.promptlens.skills.exportPromptWithPendingFindings
import io.github.playertwo1.promptlens.skills.lineDiff
import io.github.playertwo1.promptlens.skills.toMarkdown
import io.github.playertwo1.promptlens.ui.agent.MessageBubble
import io.github.playertwo1.promptlens.ui.agent.sendFailureNotice
import io.github.playertwo1.promptlens.ui.components.LensCaption
import io.github.playertwo1.promptlens.ui.components.LensCard
import io.github.playertwo1.promptlens.ui.components.LensListRow
import io.github.playertwo1.promptlens.ui.components.LensNote
import io.github.playertwo1.promptlens.ui.components.LensPrimaryButton
import io.github.playertwo1.promptlens.ui.components.LensProgress
import io.github.playertwo1.promptlens.ui.components.LensSecondaryButton
import io.github.playertwo1.promptlens.ui.components.LensSectionTitle
import io.github.playertwo1.promptlens.ui.components.announces
import io.github.playertwo1.promptlens.ui.swarm.LocalSwarmHost
import io.github.playertwo1.promptlens.ui.theme.LensTheme

/** O que ocupa a conversa quando há uma skill com registro de decisões. */
enum class SkillView { Interview, Decisions, Messages }

/** Aviso de um envio. Zero quando não há o que avisar. */
internal fun skillNotice(outcome: SendOutcome): Int = when (outcome) {
    is SendOutcome.Started, SendOutcome.LocalOnly -> 0
    SendOutcome.Busy, SendOutcome.SessionMissing -> R.string.skill_busy
    else -> sendFailureNotice(outcome)
}

/** Entrevista, decisões e proposta. Sem rolagem própria: quem chama rola (tela cheia ou balão). */
@Composable
fun InterviewPanel(
    session: ChatSession,
    store: SessionStore,
    host: SkillHost,
    view: SkillView,
    onView: (SkillView) -> Unit,
    modifier: Modifier = Modifier,
    onCustomizeSection: (() -> Unit)? = null,
) {
    val interview = session.interview ?: return
    val catalogState by host.skills.catalog.state.collectAsStateWithLifecycle()
    val resolution = remember(session.skill, session.skillPinned, catalogState) {
        session.skill?.let { host.skills.catalog.resolve(it, session.skillPinned) }
    }
    val needsVersionChoice = resolution is SkillResolution.Changed || resolution is SkillResolution.UnknownVersion
    var showVersionChoice by remember(session.id, session.skill, resolution) { mutableStateOf(needsVersionChoice) }
    var notice by remember(session.id) { mutableIntStateOf(0) }
    val report: (SendOutcome) -> Unit = { outcome ->
        if (outcome == SendOutcome.SkillVersionChanged) {
            showVersionChoice = true
            notice = 0
        } else {
            notice = skillNotice(outcome)
        }
    }
    val now = when {
        session.activeRequestId != null -> stringResource(R.string.interview_asking)
        interview.status == InterviewStatus.Paused -> stringResource(R.string.interview_paused)
        else -> interview.current?.question ?: interviewTitle(interview, host)
    }
    Column(modifier = modifier.fillMaxWidth().announces(now), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        if (notice != 0) LensNote(text = stringResource(notice), borderColor = LensTheme.colors.error)
        if (needsVersionChoice && view != SkillView.Decisions && session.activeRequestId == null) {
            if (showVersionChoice) {
                SkillVersionChoiceCard(
                    session = session,
                    resolution = resolution!!,
                    host = host,
                    onDismiss = { showVersionChoice = false },
                )
            } else {
                QuietButton(R.string.skill_version_choose) { showVersionChoice = true }
            }
        }
        if (onCustomizeSection != null && host.skills.canCustomizeSection(session) && view != SkillView.Decisions && session.activeRequestId == null) {
            SectionConflictBanner(session, host)
            QuietButton(R.string.section_customize_action, onCustomizeSection)
        }
        val current = interview.current
        when {
            view == SkillView.Decisions -> DecisionsList(session, interview, host, onView)
            session.activeRequestId != null -> WorkingStep(session, interview, store, host, onView)
            interview.status == InterviewStatus.Paused || session.skill == null -> PausedStep(session, interview, host, onView)
            current != null -> QuestionStep(session, interview, current, host, onView, report)
            showsProposal(session, interview, host) -> ProposalStep(session, interview, store, host, onView, report)
            else -> NextStep(session, interview, store, host, resolution, onView, report)
        }
    }
}

private fun showsProposal(session: ChatSession, interview: Interview, host: SkillHost): Boolean {
    val skill = session.skill?.let { host.skills.catalog.usable(it, session.skillPinned) } ?: return false
    val last = session.messages.lastOrNull { it.role == AgentRole.Assistant } ?: return false
    return skill.writesDocument && interview.proposal != null && last.state == MessageState.Completed
}

/** Escolha de versão quando o roteiro mudou ou a sessão antiga não tem digest (S8). Nada é enviado sozinho. */
@Composable
internal fun SkillVersionChoiceCard(
    session: ChatSession,
    resolution: SkillResolution,
    host: SkillHost,
    onDismiss: () -> Unit,
) {
    val ref = session.skill ?: return
    LensCard {
        when (resolution) {
            is SkillResolution.Changed -> {
                Text(
                    text = stringResource(R.string.skill_version_changed_title),
                    style = LensTheme.type.appName,
                    color = LensTheme.colors.text,
                    modifier = Modifier.semantics { heading() },
                )
                Text(
                    text = stringResource(
                        R.string.skill_version_changed_body,
                        ref.version,
                        skillName(resolution.current),
                        resolution.current.version,
                    ),
                    style = LensTheme.type.body,
                    color = LensTheme.colors.textSecondary,
                )
                if (resolution.previous != null) {
                    ButtonGap()
                    LensPrimaryButton(
                        text = stringResource(R.string.skill_version_keep_previous),
                        onClick = { host.skills.keepPreviousSkill(session.id) },
                    )
                    ButtonGap()
                    LensSecondaryButton(
                        text = stringResource(R.string.skill_version_use_new),
                        onClick = { host.skills.useCurrentSkill(session.id) },
                    )
                } else {
                    ButtonGap()
                    LensPrimaryButton(
                        text = stringResource(R.string.skill_version_use_new),
                        onClick = { host.skills.useCurrentSkill(session.id) },
                    )
                }
                ButtonGap()
                LensSecondaryButton(text = stringResource(R.string.action_cancel), onClick = onDismiss)
            }
            is SkillResolution.UnknownVersion -> {
                Text(
                    text = stringResource(R.string.skill_version_unknown_title),
                    style = LensTheme.type.appName,
                    color = LensTheme.colors.text,
                    modifier = Modifier.semantics { heading() },
                )
                Text(
                    text = stringResource(
                        R.string.skill_version_unknown_body,
                        skillName(resolution.current),
                        resolution.current.version,
                    ),
                    style = LensTheme.type.body,
                    color = LensTheme.colors.textSecondary,
                )
                ButtonGap()
                LensPrimaryButton(
                    text = stringResource(R.string.skill_version_use_current),
                    onClick = { host.skills.useCurrentSkill(session.id) },
                )
                ButtonGap()
                LensSecondaryButton(text = stringResource(R.string.action_cancel), onClick = onDismiss)
            }
            else -> Unit
        }
    }
}

/** Anel com a parte já decidida e a contagem por extenso. Abre a lista de decisões. */
@Composable
private fun InterviewProgress(title: String, interview: Interview, onOpenDecisions: () -> Unit) {
    val colors = LensTheme.colors
    val decided = interview.decided.size
    val total = interview.decisions.size
    val fraction = if (total == 0) 0f else decided / total.toFloat()
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(14.dp))
            .clickable(
                role = Role.Button,
                onClickLabel = stringResource(R.string.interview_open_decisions),
                onClick = onOpenDecisions,
            )
            .padding(vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Box(contentAlignment = Alignment.Center, modifier = Modifier.size(56.dp).clearAndSetSemantics { }) {
            Canvas(Modifier.size(52.dp)) {
                val stroke = Stroke(width = 5.dp.toPx(), cap = StrokeCap.Round)
                val inset = stroke.width / 2
                val arc = Size(size.width - stroke.width, size.height - stroke.width)
                drawArc(colors.divider, 0f, 360f, false, Offset(inset, inset), arc, style = stroke)
                if (fraction > 0f) drawArc(colors.accent, -90f, 360f * fraction, false, Offset(inset, inset), arc, style = stroke)
            }
            Text(
                text = "${(fraction * 100).toInt()}%",
                // Dentro do anel o tamanho é fixo; a contagem por extenso ao lado acompanha a fonte do sistema.
                style = LensTheme.type.caption.copy(fontSize = with(LocalDensity.current) { 12.dp.toSp() }),
                fontWeight = FontWeight.SemiBold,
                color = colors.text,
            )
        }
        Column(modifier = Modifier.weight(1f)) {
            Text(text = title, style = LensTheme.type.appName, color = colors.text)
            LensCaption(
                (if (decided == 0) stringResource(R.string.interview_none_decided) else pluralStringResource(R.plurals.interview_decided, decided, decided)) + " · " +
                    pluralStringResource(R.plurals.interview_open, interview.open.size, interview.open.size),
            )
        }
        Icon(
            painter = painterResource(R.drawable.ic_arrow_right),
            contentDescription = null,
            tint = colors.textSecondary,
            modifier = Modifier.size(18.dp),
        )
    }
}

@Composable
private fun interviewTitle(interview: Interview, host: SkillHost): String = host.skills.catalog.find(interview.skill.id)?.let { skillName(it) } ?: stringResource(R.string.library_skills_title)

@Composable
private fun QuestionText(text: String) {
    Text(
        text = text,
        style = LensTheme.type.title.copy(fontSize = LensTheme.type.appName.fontSize * 1.25f, lineHeight = LensTheme.type.title.lineHeight),
        color = LensTheme.colors.text,
        modifier = Modifier.fillMaxWidth().padding(vertical = 4.dp).semantics { heading() },
    )
}

@Composable
private fun WorkingStep(
    session: ChatSession,
    interview: Interview,
    store: SessionStore,
    host: SkillHost,
    onView: (SkillView) -> Unit,
) {
    val writes = session.skill?.let { host.skills.catalog.usable(it, session.skillPinned) }?.writesDocument == true
    InterviewProgress(interviewTitle(interview, host), interview) { onView(SkillView.Decisions) }
    LensCaption(stringResource(if (writes) R.string.interview_writing else R.string.interview_asking))
    LensProgress(fraction = null)
    if (writes) {
        val partial = session.messages.lastOrNull { it.role == AgentRole.Assistant }?.text.orEmpty()
        if (partial.isNotEmpty()) Text(text = partial, style = LensTheme.type.body, color = LensTheme.colors.textSecondary)
    }
    LensSecondaryButton(text = stringResource(R.string.conversa_cancel), onClick = { store.cancel(session.id) })
}

@Composable
private fun PausedStep(session: ChatSession, interview: Interview, host: SkillHost, onView: (SkillView) -> Unit) {
    InterviewProgress(interviewTitle(interview, host), interview) { onView(SkillView.Decisions) }
    LensNote(text = stringResource(R.string.interview_paused))
    LensPrimaryButton(text = stringResource(R.string.interview_resume), onClick = { host.skills.resume(session.id) })
    LensSecondaryButton(text = stringResource(R.string.interview_show_messages), onClick = { onView(SkillView.Messages) })
}

private const val CUSTOM_ANSWER = -1

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun QuestionStep(
    session: ChatSession,
    interview: Interview,
    decision: Decision,
    host: SkillHost,
    onView: (SkillView) -> Unit,
    report: (SendOutcome) -> Unit,
) {
    val skillId = decision.skillId ?: interview.skill.id
    val grill = skillId == BuiltInSkills.GRILL_ME
    val brainstorm = skillId == BuiltInSkills.BRAINSTORM
    val recommendation = decision.recommendation
    // A sugestão que não é uma das opções vira a primeira delas.
    val options = remember(decision) {
        if (recommendation == null || decision.options.any { it.title == recommendation }) {
            decision.options
        } else {
            listOf(DecisionOption(recommendation)) + decision.options
        }
    }
    val answered = decision.answer
    val first = remember(decision) {
        when {
            answered != null -> options.indexOfFirst { it.title == answered }
            recommendation != null -> options.indexOfFirst { it.title == recommendation }
            else -> CUSTOM_ANSWER
        }
    }
    val key = "${session.id}/${decision.id}/${decision.revision}/${decision.question}"
    var selected by rememberDraft(session.isPrivate, key, "escolha") { first }
    var custom by rememberDraft(session.isPrivate, key) { if (first == CUSTOM_ANSWER) answered.orEmpty() else "" }
    var reason by rememberDraft(session.isPrivate, key, "motivo") { decision.reason.orEmpty() }
    var showReason by rememberDraft(session.isPrivate, key, "mostrar motivo") { decision.reason != null }

    InterviewProgress(interviewTitle(interview, host), interview) { onView(SkillView.Decisions) }
    if (grill) {
        Text(
            text = stringResource(R.string.grill_premise),
            style = LensTheme.type.caption,
            fontWeight = FontWeight.SemiBold,
            color = LensTheme.colors.accent,
        )
    }
    decision.impact?.let { impact ->
        val impactLabel = when (impact) {
            3 -> R.string.interview_impact_high
            2 -> R.string.interview_impact_medium
            else -> R.string.interview_impact_low
        }
        LensCaption(stringResource(impactLabel))
    }
    QuestionText(decision.question)
    if (decision.status == DecisionStatus.Review) {
        LensNote(text = stringResource(R.string.decision_review_note), borderColor = LensTheme.colors.approval)
    }
    if (decision.context.isNotEmpty()) {
        if (grill) {
            LensCard {
                LensCaption(stringResource(R.string.grill_counterexample))
                Text(text = decision.context, style = LensTheme.type.body, color = LensTheme.colors.text)
            }
        } else {
            Text(text = decision.context, style = LensTheme.type.body, color = LensTheme.colors.textSecondary)
        }
    }
    if (brainstorm && options.isNotEmpty()) {
        LensCaption(pluralStringResource(R.plurals.brainstorm_count, options.size, options.size))
    }
    Column(modifier = Modifier.selectableGroup(), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        options.forEachIndexed { index, option ->
            val isSuggestion = option.title == recommendation
            OptionCard(
                title = if (brainstorm) "%02d · %s".format(index + 1, option.title) else option.title,
                detail = option.detail,
                badge = if (isSuggestion) stringResource(if (grill) R.string.grill_suggestion else R.string.option_recommended) else null,
                why = if (isSuggestion) decision.why else null,
                selected = selected == index,
                onSelect = { selected = index },
            )
        }
        if (options.isNotEmpty()) {
            OptionCard(
                title = stringResource(if (grill) R.string.grill_other else R.string.option_other),
                detail = stringResource(if (brainstorm) R.string.brainstorm_other_detail else R.string.option_other_detail),
                selected = selected == CUSTOM_ANSWER,
                onSelect = { selected = CUSTOM_ANSWER },
            )
        }
    }
    if (selected == CUSTOM_ANSWER) {
        SkillTextField(
            value = custom,
            onValueChange = { custom = it },
            label = stringResource(R.string.option_answer_label),
            minLines = 2,
            modifier = Modifier.testTag("skill_custom_answer"),
        )
    }
    if (showReason) {
        SkillTextField(value = reason, onValueChange = { reason = it }, label = stringResource(R.string.decision_reason_label))
    }
    val answer = options.getOrNull(selected)?.title ?: custom
    val changed = answered != null && answer.trim() != answered
    val affected = if (changed) interview.dependentsOf(decision.id).size else 0
    if (affected > 0) {
        LensNote(
            text = pluralStringResource(R.plurals.decision_affects, affected, affected),
            borderColor = LensTheme.colors.approval,
        )
    }
    LensPrimaryButton(
        text = when {
            answered != null && !changed -> stringResource(R.string.decision_keep)
            brainstorm && selected != CUSTOM_ANSWER -> stringResource(R.string.brainstorm_choose, selected + 1)
            grill -> stringResource(R.string.grill_register)
            recommendation != null && answer == recommendation -> stringResource(R.string.option_confirm_recommended)
            else -> stringResource(R.string.option_confirm)
        },
        // Depois de escolher um caminho do brainstorm, a pessoa decide para onde levá-lo.
        onClick = { report(host.skills.answer(session.id, decision.id, answer, reason, askNext = !brainstorm)) },
        enabled = answer.isNotBlank(),
    )
    if (brainstorm && answered == null) {
        val turn = stringResource(R.string.brainstorm_reject_turn)
        LensSecondaryButton(
            text = stringResource(R.string.brainstorm_reject),
            onClick = { report(host.skills.askNext(session.id, turn)) },
        )
    }
    if (answered == null) {
        val label = stringResource(R.string.option_leave_open)
        LensSecondaryButton(text = label, onClick = { report(host.skills.skip(session.id, decision.id, label)) })
    }
    FlowRow(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
        if (!showReason) QuietButton(R.string.decision_add_reason) { showReason = true }
        QuietButton(R.string.interview_pause) { host.skills.pause(session.id) }
        QuietButton(R.string.interview_show_messages) { onView(SkillView.Messages) }
    }
}

@Composable
internal fun QuietButton(label: Int, onClick: () -> Unit) {
    TextButton(onClick = onClick) {
        Text(text = stringResource(label), style = LensTheme.type.caption, color = LensTheme.colors.accent)
    }
}

@Composable
private fun OptionCard(
    title: String,
    detail: String,
    selected: Boolean,
    onSelect: () -> Unit,
    badge: String? = null,
    why: String? = null,
) {
    val colors = LensTheme.colors
    val shape = RoundedCornerShape(16.dp)
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(min = 56.dp)
            .clip(shape)
            .background(if (selected) colors.accent.copy(alpha = 0.10f) else colors.surface)
            .border(1.dp, if (selected) colors.accent else colors.divider, shape)
            .selectable(selected = selected, role = Role.RadioButton, onClick = onSelect)
            .padding(horizontal = 14.dp, vertical = 12.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        RadioButton(
            selected = selected,
            onClick = null,
            colors = RadioButtonDefaults.colors(selectedColor = colors.accent, unselectedColor = colors.control),
            modifier = Modifier.padding(top = 1.dp),
        )
        Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            if (badge != null) {
                Text(text = badge, style = LensTheme.type.caption, fontWeight = FontWeight.SemiBold, color = colors.accent)
            }
            Text(text = title, style = LensTheme.type.action, color = colors.text)
            if (detail.isNotEmpty()) LensCaption(detail)
            if (!why.isNullOrEmpty()) LensCaption(why, modifier = Modifier.padding(top = 4.dp))
        }
    }
}

/** Sem pergunta na tela: falha, fim de rodada, escolha registrada ou fim das lacunas. A pessoa decide o próximo passo. */
@Composable
private fun NextStep(
    session: ChatSession,
    interview: Interview,
    store: SessionStore,
    host: SkillHost,
    resolution: SkillResolution?,
    onView: (SkillView) -> Unit,
    report: (SendOutcome) -> Unit,
) {
    val skill = (resolution as? SkillResolution.Matched)?.skill
    val last = session.messages.lastOrNull { it.role == AgentRole.Assistant }
    val failed = last != null && last.state.canResend()
    val unreadable = skill?.asksQuestions == true &&
        last?.state == MessageState.Completed &&
        SkillProtocol.parseReply(last.text) == null
    val cycle = interview.cycle
    val atCycleLimit = cycle != null && cycle.reachedLimit && !interview.exhausted
    InterviewProgress(interviewTitle(interview, host), interview) { onView(SkillView.Decisions) }
    when {
        resolution == SkillResolution.Unavailable -> LensNote(text = stringResource(R.string.skill_unavailable), borderColor = LensTheme.colors.approval)
        failed -> MessageBubble(
            message = last,
            request = session.messages.getOrNull(session.messages.indexOf(last) - 1),
            onRetry = { report(store.resend(session.id)) },
            structured = skill?.asksQuestions == true,
        )
        unreadable -> {
            LensNote(text = stringResource(R.string.interview_unreadable), borderColor = LensTheme.colors.approval)
            Text(text = last.text, style = LensTheme.type.body, color = LensTheme.colors.textSecondary)
        }
        interview.exhausted -> {
            QuestionText(stringResource(R.string.interview_done))
            last?.let { SkillProtocol.parseReply(it.text)?.summary }?.takeIf { it.isNotEmpty() }?.let {
                Text(text = it, style = LensTheme.type.body, color = LensTheme.colors.textSecondary)
            }
        }
        atCycleLimit -> {
            QuestionText(stringResource(R.string.interview_cycle_limit_title, cycle!!.asked, cycle.limit))
            LensCaption(stringResource(R.string.interview_cycle_limit_body))
            val remaining = interview.pendingByImpact
            if (remaining.isNotEmpty()) {
                LensSectionTitle(text = stringResource(R.string.interview_remaining_gaps))
                Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    remaining.forEach { gap ->
                        Text(text = "• ${gap.question}", style = LensTheme.type.body, color = LensTheme.colors.textSecondary)
                    }
                }
            }
        }
        else -> QuestionText(stringResource(R.string.interview_registered))
    }
    if (!failed && skill != null && !interview.exhausted) {
        if (atCycleLimit) {
            val newRoundTurn = stringResource(R.string.interview_new_round_turn)
            LensPrimaryButton(
                text = stringResource(R.string.interview_new_round),
                onClick = { report(host.skills.newRound(session.id, newRoundTurn)) },
            )
        } else {
            val turn = stringResource(if (skill.writesDocument) R.string.proposal_regenerate else R.string.interview_next)
            LensPrimaryButton(text = turn, onClick = { report(host.skills.askNext(session.id, turn)) })
        }
    }
    // O resultado da skill em uso vem antes dos que sobraram das anteriores.
    val results = listOf(BuiltInSkills.ASSESS, BuiltInSkills.QUALITY_REVIEW, BuiltInSkills.INVESTIGATE_BUG)
    results.sortedBy { it != interview.skill.id }.forEach { id ->
        when (id) {
            BuiltInSkills.ASSESS -> interview.assessment?.let { AssessmentCard(session, it, host, report) }
            BuiltInSkills.QUALITY_REVIEW -> if (interview.findings.isNotEmpty()) {
                QualityReviewCard(session, interview, host, report)
            }
            BuiltInSkills.INVESTIGATE_BUG -> interview.bug?.let {
                BugInvestigationCard(session, interview, it, host, report)
            }
        }
    }
    HandoffRows(session, host, report, except = if (interview.exhausted || skill == null) null else skill.id)
    QuietButton(R.string.interview_show_messages) { onView(SkillView.Messages) }
}

@Composable
private fun findingKindLabel(kind: FindingKind): String = stringResource(
    when (kind) {
        FindingKind.Ausencia -> R.string.quality_kind_ausencia
        FindingKind.Ambiguidade -> R.string.quality_kind_ambiguidade
        FindingKind.Contradicao -> R.string.quality_kind_contradicao
    },
)

@Composable
private fun findingStatusLabel(status: FindingStatus): String = stringResource(
    when (status) {
        FindingStatus.Pendente -> R.string.quality_status_pendente
        FindingStatus.Corrigido -> R.string.quality_status_corrigido
        FindingStatus.Inaplicavel -> R.string.quality_status_inaplicavel
    },
)

/** Nos cartões, cada botão respira do que vem antes. */
@Composable
private fun ButtonGap() = Spacer(modifier = Modifier.height(8.dp))

/** Achados de revisão de qualidade (S13): corrigir com diff antes de aceitar, inaplicável com motivo ou manter pendente. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun QualityReviewCard(
    session: ChatSession,
    interview: Interview,
    host: SkillHost,
    report: (SendOutcome) -> Unit,
) {
    val openHeading = stringResource(R.string.proposal_open_heading)
    val reevaluateTurn = stringResource(R.string.quality_reevaluate_turn)
    var fixingId by remember(session.id, interview.revision) { mutableStateOf<String?>(null) }
    var editedGoal by rememberDraft(session.isPrivate, session.id, fixingId) { interview.goal }
    var inapplicableId by remember(session.id, interview.revision) { mutableStateOf<String?>(null) }
    var inapplicableNote by rememberDraft(session.isPrivate, session.id, inapplicableId) { "" }

    LensCard {
        Text(
            text = stringResource(R.string.quality_title),
            style = LensTheme.type.appName,
            color = LensTheme.colors.text,
            modifier = Modifier.semantics { heading() },
        )
        val pendingIds = interview.pendingFindings.map { it.id }
        interview.findings.forEach { finding: QualityFinding ->
            val header = buildString {
                append(findingKindLabel(finding.kind))
                if (finding.domain.isNotEmpty()) append(" · ").append(finding.domain)
                append(" · ").append(findingStatusLabel(finding.status))
            }
            LensCaption(header)
            finding.quote?.let { q ->
                Text(
                    text = stringResource(R.string.quality_quote, q),
                    style = LensTheme.type.caption,
                    color = LensTheme.colors.textSecondary,
                )
            }
            if (finding.why.isNotEmpty()) {
                Text(text = finding.why, style = LensTheme.type.body, color = LensTheme.colors.text)
            }
            if (finding.question.isNotEmpty()) {
                Text(text = finding.question, style = LensTheme.type.body, color = LensTheme.colors.textSecondary)
            }
            finding.note?.let { n ->
                LensCaption(n)
            }
            if (fixingId == finding.id) {
                SkillTextField(
                    value = editedGoal,
                    onValueChange = { editedGoal = it },
                    label = stringResource(R.string.quality_fix_label),
                    minLines = 3,
                )
                val diff = remember(interview.goal, editedGoal) { lineDiff(interview.goal, editedGoal) }
                LensCaption(stringResource(R.string.quality_fix_diff))
                DiffLines(diff.filter { it.kind == DiffKind.Same || it.text.isNotBlank() })
                ButtonGap()
                LensPrimaryButton(
                    text = stringResource(R.string.quality_fix_accept),
                    onClick = {
                        report(host.skills.fixFinding(session.id, finding.id, editedGoal))
                        fixingId = null
                    },
                    enabled = editedGoal.isNotBlank() && editedGoal.trim() != interview.goal.trim(),
                )
                ButtonGap()
                LensSecondaryButton(text = stringResource(R.string.action_cancel), onClick = { fixingId = null })
            } else if (inapplicableId == finding.id) {
                SkillTextField(
                    value = inapplicableNote,
                    onValueChange = { inapplicableNote = it },
                    label = stringResource(R.string.quality_inapplicable_reason),
                    minLines = 2,
                )
                ButtonGap()
                LensPrimaryButton(
                    text = stringResource(R.string.quality_inapplicable_confirm),
                    onClick = {
                        report(host.skills.markFindingInapplicable(session.id, finding.id, inapplicableNote))
                        inapplicableId = null
                        inapplicableNote = ""
                    },
                    enabled = inapplicableNote.isNotBlank(),
                )
                ButtonGap()
                LensSecondaryButton(text = stringResource(R.string.action_cancel), onClick = { inapplicableId = null })
            } else {
                FlowRow(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    QuietButton(R.string.quality_fix) {
                        inapplicableId = null
                        editedGoal = interview.goal
                        fixingId = finding.id
                    }
                    QuietButton(R.string.quality_inapplicable) {
                        fixingId = null
                        inapplicableNote = finding.note.orEmpty()
                        inapplicableId = finding.id
                    }
                    if (finding.status != FindingStatus.Pendente) {
                        QuietButton(R.string.quality_keep_pending) {
                            report(host.skills.keepFindingPending(session.id, finding.id))
                        }
                    } else if (pendingIds.size > 1) {
                        QuietButton(R.string.quality_reevaluate_one) {
                            report(host.skills.reevaluateFindings(session.id, listOf(finding.id), reevaluateTurn))
                        }
                    }
                }
            }
        }
        if (pendingIds.isNotEmpty()) {
            ButtonGap()
            LensPrimaryButton(
                text = stringResource(R.string.quality_reevaluate),
                onClick = { report(host.skills.reevaluateFindings(session.id, pendingIds, reevaluateTurn)) },
            )
        }
        ButtonGap()
        LensSecondaryButton(
            text = stringResource(R.string.quality_export_editor),
            onClick = { host.useInEditor(interview.exportPromptWithPendingFindings(openHeading)) },
        )
    }
}

/** Investigação de bug (S14): sem passos e observado só coleta; correção exige aprovação; nada é executado pelo app. */
@Composable
private fun BugInvestigationCard(
    session: ChatSession,
    interview: Interview,
    bug: BugInvestigation,
    host: SkillHost,
    report: (SendOutcome) -> Unit,
) {
    val normalized = bug.normalized()
    val diagnosis = normalized.diagnosis
    var proofConfig by rememberDraft(session.isPrivate, session.id, "bug_config") {
        normalized.before?.config ?: normalized.after?.config ?: normalized.environment.orEmpty()
    }
    LensCard {
        Text(
            text = stringResource(R.string.bug_title),
            style = LensTheme.type.appName,
            color = LensTheme.colors.text,
            modifier = Modifier.semantics { heading() },
        )
        BugReport(session, normalized, host, report)
        if (!normalized.hasReproduction) {
            LensNote(text = stringResource(R.string.bug_collect_only), borderColor = LensTheme.colors.approval)
        }
        if (diagnosis == null || !diagnosis.certain) {
            LensNote(text = stringResource(R.string.bug_uncertain), borderColor = LensTheme.colors.approval)
        }
        if (diagnosis != null) {
            if (diagnosis.evidence.isNotEmpty()) {
                LensSectionTitle(text = stringResource(R.string.bug_evidence))
                diagnosis.evidence.forEach { item ->
                    Text(text = "• $item", style = LensTheme.type.body, color = LensTheme.colors.text)
                }
            }
            if (normalized.hasReproduction) {
                diagnosis.hypothesis?.let { h ->
                    LensSectionTitle(text = stringResource(R.string.bug_hypothesis))
                    Text(text = h, style = LensTheme.type.body, color = LensTheme.colors.text)
                }
                diagnosis.rival?.let { r ->
                    LensSectionTitle(text = stringResource(R.string.bug_rival))
                    Text(text = r, style = LensTheme.type.body, color = LensTheme.colors.textSecondary)
                }
            }
            if (diagnosis.collect.isNotEmpty()) {
                LensSectionTitle(text = stringResource(R.string.bug_collect_title))
                diagnosis.collect.forEach { item ->
                    Text(text = "• $item", style = LensTheme.type.body, color = LensTheme.colors.textSecondary)
                }
            }
        }
        if (normalized.canApprove && !normalized.approved) {
            ButtonGap()
            LensPrimaryButton(
                text = stringResource(R.string.bug_approve),
                onClick = { report(host.skills.approveBugDiagnosis(session.id, approved = true)) },
            )
            ButtonGap()
            LensSecondaryButton(
                text = stringResource(R.string.bug_reject),
                onClick = { report(host.skills.approveBugDiagnosis(session.id, approved = false)) },
            )
        }
        if (normalized.approved) {
            LensNote(text = stringResource(R.string.bug_approved_note), borderColor = LensTheme.colors.success)
            LensNote(
                text = stringResource(
                    if (normalized.regressionProven) R.string.bug_regression_proven else R.string.bug_regression_missing,
                ),
                borderColor = if (normalized.regressionProven) LensTheme.colors.success else LensTheme.colors.approval,
            )
            SkillTextField(
                value = proofConfig,
                onValueChange = { proofConfig = it },
                label = stringResource(R.string.bug_proof_config),
            )
            ButtonGap()
            LensSecondaryButton(
                text = stringResource(R.string.bug_proof_before_fail),
                onClick = {
                    report(host.skills.recordBugProof(session.id, before = RegressionProof(proofConfig, "fail")))
                },
                enabled = proofConfig.isNotBlank(),
            )
            ButtonGap()
            LensSecondaryButton(
                text = stringResource(R.string.bug_proof_after_pass),
                onClick = {
                    report(host.skills.recordBugProof(session.id, after = RegressionProof(proofConfig, "pass")))
                },
                enabled = proofConfig.isNotBlank(),
            )
            interview.bugFixPrompt()?.let { prompt ->
                ButtonGap()
                LensPrimaryButton(
                    text = stringResource(R.string.bug_use_fix_prompt),
                    onClick = { host.useInEditor(prompt) },
                )
                LocalSwarmHost.current?.let { swarm ->
                    ButtonGap()
                    LensSecondaryButton(
                        text = stringResource(R.string.bug_delegate),
                        onClick = { swarm.openWithGoal(session, prompt) },
                    )
                }
            }
        }
    }
}

/** O relato que a IA capturou, sempre visível e corrigível pela pessoa antes de aprovar. */
@Composable
private fun BugReport(
    session: ChatSession,
    bug: BugInvestigation,
    host: SkillHost,
    report: (SendOutcome) -> Unit,
) {
    val labels = listOf(
        R.string.bug_version,
        R.string.bug_environment,
        R.string.bug_steps,
        R.string.bug_expected,
        R.string.bug_observed,
        R.string.bug_frequency,
    )
    val saved = listOf(bug.version, bug.environment, bug.steps, bug.expected, bug.observed, bug.frequency)
    var editing by remember(session.id, saved) { mutableStateOf(false) }
    if (!editing) {
        labels.forEachIndexed { i, label ->
            LensCaption(stringResource(label))
            Text(
                text = saved[i] ?: stringResource(R.string.bug_field_missing),
                style = LensTheme.type.body,
                color = if (saved[i] == null) LensTheme.colors.textSecondary else LensTheme.colors.text,
            )
        }
        QuietButton(R.string.bug_report_edit) { editing = true }
        return
    }
    val drafts = labels.mapIndexed { i, label ->
        rememberDraft(session.isPrivate, session.id, "bug_field_$label") { saved[i].orEmpty() }
    }
    labels.forEachIndexed { i, label ->
        SkillTextField(
            value = drafts[i].value,
            onValueChange = { drafts[i].value = it },
            label = stringResource(label),
        )
    }
    ButtonGap()
    LensPrimaryButton(
        text = stringResource(R.string.bug_report_save),
        onClick = {
            val (version, environment, steps, expected, observed) = drafts.map { it.value }
            report(
                host.skills.updateBugReport(
                    session.id,
                    version,
                    environment,
                    steps,
                    expected,
                    observed,
                    drafts.last().value,
                ),
            )
            editing = false
        },
    )
    ButtonGap()
    LensSecondaryButton(text = stringResource(R.string.action_cancel), onClick = { editing = false })
}

@Composable
private fun verdictLabel(verdict: AssessmentVerdict): String = stringResource(
    when (verdict) {
        AssessmentVerdict.Avancar -> R.string.assess_verdict_avancar
        AssessmentVerdict.Experimentar -> R.string.assess_verdict_experimentar
        AssessmentVerdict.Adiar -> R.string.assess_verdict_adiar
        AssessmentVerdict.Encerrar -> R.string.assess_verdict_encerrar
    },
)

/** Parecer da avaliação de ideia (S11). A recomendação da IA nunca vira veredito; avançar abre Planejar só por toque. */
@Composable
private fun AssessmentCard(
    session: ChatSession,
    assessment: IdeaAssessment,
    host: SkillHost,
    report: (SendOutcome) -> Unit,
) {
    val key = "${session.id}/assess/${assessment.basedOn}/${assessment.verdict?.wire.orEmpty()}"
    var chosenName by rememberDraft(session.isPrivate, key, "verdict") { assessment.verdict?.wire.orEmpty() }
    var reason by rememberDraft(session.isPrivate, key, "reason") { assessment.reason.orEmpty() }
    val chosen = AssessmentVerdict.fromWire(chosenName)

    LensCard {
        Text(
            text = stringResource(R.string.assess_title),
            style = LensTheme.type.appName,
            color = LensTheme.colors.text,
            modifier = Modifier.semantics { heading() },
        )
        assessment.recommendation?.let { rec ->
            LensCaption(stringResource(R.string.assess_recommendation, verdictLabel(rec)))
        }
        if (assessment.facts.isNotEmpty()) {
            LensSectionTitle(text = stringResource(R.string.assess_facts))
            assessment.facts.forEach { fact ->
                Text(
                    text = "• ${fact.text} (${fact.source})",
                    style = LensTheme.type.body,
                    color = LensTheme.colors.text,
                )
            }
        }
        if (assessment.assumptions.isNotEmpty()) {
            LensSectionTitle(text = stringResource(R.string.assess_assumptions))
            assessment.assumptions.forEach { item ->
                Text(text = "• $item", style = LensTheme.type.body, color = LensTheme.colors.textSecondary)
            }
        }
        if (assessment.gaps.isNotEmpty()) {
            LensSectionTitle(text = stringResource(R.string.assess_gaps))
            assessment.gaps.forEach { item ->
                Text(text = "• $item", style = LensTheme.type.body, color = LensTheme.colors.textSecondary)
            }
        }
        assessment.experiment?.let { exp ->
            LensSectionTitle(text = stringResource(R.string.assess_experiment))
            if (exp.action.isNotEmpty()) {
                Text(text = exp.action, style = LensTheme.type.body, color = LensTheme.colors.text)
            }
            if (exp.abandon.isNotEmpty()) {
                LensCaption(stringResource(R.string.assess_abandon, exp.abandon))
            }
        }
        LensSectionTitle(text = stringResource(R.string.assess_verdict_label))
        Column(modifier = Modifier.selectableGroup(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            AssessmentVerdict.entries.forEach { option ->
                OptionCard(
                    title = verdictLabel(option),
                    detail = "",
                    selected = chosen == option,
                    onSelect = { chosenName = option.wire },
                )
            }
        }
        SkillTextField(
            value = reason,
            onValueChange = { reason = it },
            label = stringResource(R.string.assess_reason_label),
            minLines = 2,
        )
        ButtonGap()
        LensPrimaryButton(
            text = stringResource(R.string.assess_save_verdict),
            onClick = { report(host.skills.recordAssessmentVerdict(session.id, chosen, reason)) },
            enabled = chosen != null,
        )
        assessment.verdict?.let { saved ->
            LensNote(
                text = stringResource(R.string.assess_verdict_saved, assessment.basedOn, verdictLabel(saved)),
                borderColor = LensTheme.colors.success,
            )
            if (saved == AssessmentVerdict.Avancar) {
                ButtonGap()
                LensSecondaryButton(
                    text = stringResource(
                        if (assessment.specSessionId != null) R.string.assess_reopen_plan else R.string.assess_open_plan,
                    ),
                    onClick = { host.skills.openSpecificationFromAssessment(session.id) },
                )
            }
        }
    }
}

/** Leva o mesmo registro de decisões para outra skill. */
@Composable
private fun HandoffRows(session: ChatSession, host: SkillHost, report: (SendOutcome) -> Unit, except: String?) {
    LensSectionTitle(text = stringResource(R.string.interview_continue_with))
    Column {
        BuiltInSkills.all.filter { it.id != except }.forEach { skill ->
            val turn = stringResource(R.string.interview_continue_turn, skillName(skill))
            SkillRow(skill) { report(host.skills.start(session.id, skill.id, "", turn)) }
        }
    }
}

/** Todas as decisões, com motivo e alternativas descartadas. Tocar em uma permite corrigir. */
@Composable
private fun DecisionsList(session: ChatSession, interview: Interview, host: SkillHost, onView: (SkillView) -> Unit) {
    val context = LocalContext.current
    val busy = session.activeRequestId != null
    val labels = InterviewExportLabels(
        title = stringResource(R.string.decisions_title),
        goal = stringResource(R.string.export_goal),
        decided = stringResource(R.string.export_decided),
        open = stringResource(R.string.proposal_open_heading),
        reason = stringResource(R.string.export_reason),
        discarded = stringResource(R.string.export_discarded),
        review = stringResource(R.string.export_review),
        assessment = stringResource(R.string.assess_title),
        facts = stringResource(R.string.assess_facts),
        assumptions = stringResource(R.string.assess_assumptions),
        gaps = stringResource(R.string.assess_gaps),
        experiment = stringResource(R.string.assess_experiment),
        abandon = stringResource(R.string.assess_abandon_label),
        verdict = stringResource(R.string.assess_verdict_label),
        pendingFindings = stringResource(R.string.quality_pending_title),
        bugInvestigation = stringResource(R.string.bug_title),
        regressionProven = stringResource(R.string.bug_regression_proven),
        regressionMissing = stringResource(R.string.bug_regression_missing),
        bugVersion = stringResource(R.string.bug_version),
        bugEnvironment = stringResource(R.string.bug_environment),
        bugSteps = stringResource(R.string.bug_steps),
        bugExpected = stringResource(R.string.bug_expected),
        bugObserved = stringResource(R.string.bug_observed),
        bugFrequency = stringResource(R.string.bug_frequency),
        bugEvidence = stringResource(R.string.bug_evidence),
        bugHypothesis = stringResource(R.string.bug_hypothesis),
        bugRival = stringResource(R.string.bug_rival),
        bugCollect = stringResource(R.string.bug_collect_title),
        verdictNames = AssessmentVerdict.entries.associateWith { verdictLabel(it) },
        findingKinds = FindingKind.entries.associateWith { findingKindLabel(it) },
    )
    val chooser = stringResource(R.string.decisions_export)
    var exportFailed by remember { mutableStateOf(false) }
    Text(
        text = labels.title,
        style = LensTheme.type.title,
        color = LensTheme.colors.text,
        modifier = Modifier.semantics { heading() },
    )
    LensCaption(interview.goal)
    if (interview.decisions.isEmpty()) LensCaption(stringResource(R.string.decisions_empty))
    Column {
        interview.decisions.forEach { d ->
            val status = when {
                d.status == DecisionStatus.Decided -> d.answer.orEmpty()
                d.status == DecisionStatus.Review -> stringResource(R.string.decision_in_review, d.answer.orEmpty())
                else -> stringResource(R.string.decision_open)
            }
            LensListRow(
                headline = d.question,
                supporting = listOfNotNull(
                    status,
                    d.reason?.let { "${labels.reason}: $it" },
                    d.discarded.takeIf { it.isNotEmpty() }?.let { list -> "${labels.discarded}: ${list.joinToString("; ") { it.title }}" },
                ).joinToString("\n"),
                horizontalPadding = 0.dp,
                trailing = {
                    Icon(
                        painter = painterResource(if (d.status == DecisionStatus.Decided) R.drawable.ic_check else R.drawable.ic_arrow_right),
                        contentDescription = null,
                        tint = if (d.status == DecisionStatus.Decided) LensTheme.colors.success else LensTheme.colors.textSecondary,
                        modifier = Modifier.size(18.dp),
                    )
                },
                onClick = if (busy) {
                    null
                } else {
                    {
                        if (interview.status == InterviewStatus.Paused || session.skill == null) host.skills.resume(session.id)
                        host.skills.revisit(session.id, d.id)
                        onView(SkillView.Interview)
                    }
                },
            )
        }
    }
    if (exportFailed) LensNote(text = stringResource(R.string.export_failed), borderColor = LensTheme.colors.error)
    LensPrimaryButton(text = stringResource(R.string.interview_back), onClick = { onView(SkillView.Interview) })
    LensSecondaryButton(
        text = chooser,
        onClick = {
            val send = Intent(Intent.ACTION_SEND).apply {
                type = "text/markdown"
                putExtra(Intent.EXTRA_TITLE, labels.title)
                putExtra(Intent.EXTRA_TEXT, interview.toMarkdown(labels))
            }
            exportFailed = try {
                context.startActivity(Intent.createChooser(send, chooser).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                false
            } catch (missing: android.content.ActivityNotFoundException) {
                true
            }
        },
    )
    LensSecondaryButton(text = stringResource(R.string.interview_show_messages), onClick = { onView(SkillView.Messages) })
}
