package io.github.playertwo1.promptlens.ui.skills

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.agent.AgentRole
import io.github.playertwo1.promptlens.agent.ChatSession
import io.github.playertwo1.promptlens.agent.SendOutcome
import io.github.playertwo1.promptlens.skills.BuiltInSkills
import io.github.playertwo1.promptlens.skills.Skill
import io.github.playertwo1.promptlens.skills.SkillCapability
import io.github.playertwo1.promptlens.skills.SkillResolution
import io.github.playertwo1.promptlens.ui.components.LensCaption
import io.github.playertwo1.promptlens.ui.components.LensChip
import io.github.playertwo1.promptlens.ui.components.LensNote
import io.github.playertwo1.promptlens.ui.components.LensPrimaryButton
import io.github.playertwo1.promptlens.ui.components.LensSecondaryButton
import io.github.playertwo1.promptlens.ui.components.LensSectionTitle
import io.github.playertwo1.promptlens.ui.theme.LensTheme

/** Escolha de skill dentro de uma conversa ou do balão. Sem rolagem própria. */
@Composable
fun SkillPicker(
    session: ChatSession,
    host: SkillHost,
    /** Texto do campo da conversa: vira o pedido. Sem ele, vale a última fala da pessoa. */
    draft: String,
    /** Verdadeiro quando o texto do campo foi usado e pode ser limpo. */
    onDone: (Boolean) -> Unit,
    modifier: Modifier = Modifier,
) {
    val state by host.skills.catalog.state.collectAsStateWithLifecycle()
    var notice by remember { mutableIntStateOf(0) }
    var guide by remember { mutableStateOf<Skill?>(null) }
    val usesDraft = draft.isNotBlank()
    val goal = draft.ifBlank { session.messages.lastOrNull { it.role == AgentRole.User }?.text.orEmpty() }

    fun choose(skill: Skill) {
        if (skill.capability == SkillCapability.GuidesChat) {
            guide = skill
            return
        }
        val outcome = host.skills.start(session.id, skill.id, goal, if (usesDraft) draft else goal)
        if (outcome is SendOutcome.Started) onDone(usesDraft) else notice = if (outcome == SendOutcome.EmptyText) R.string.skill_needs_goal else skillNotice(outcome)
    }

    fun use(skill: Skill, once: Boolean) {
        if (host.skills.guide(session.id, skill.id, once)) onDone(false) else notice = R.string.skill_busy
    }

    Column(modifier = modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        LensSectionTitle(text = stringResource(R.string.skill_choose))
        if (notice != 0) LensNote(text = stringResource(notice), borderColor = LensTheme.colors.error)
        val chosen = guide
        if (chosen != null) {
            LensCaption(skillName(chosen), modifier = Modifier.padding(bottom = 8.dp))
            LensPrimaryButton(text = stringResource(R.string.skill_guide_session), onClick = { use(chosen, once = false) })
            LensSecondaryButton(text = stringResource(R.string.skill_guide_once), onClick = { use(chosen, once = true) })
            LensSecondaryButton(text = stringResource(R.string.action_back), onClick = { guide = null })
            return@Column
        }
        if (session.interview == null) {
            LensCaption(
                if (goal.isBlank()) stringResource(R.string.skill_needs_goal) else stringResource(R.string.skill_goal_preview, goal.take(160)),
            )
        }
        (BuiltInSkills.all + state.imported.filter { it.compatible }).forEach { skill -> SkillRow(skill) { choose(skill) } }
        LensSecondaryButton(text = stringResource(R.string.action_cancel), onClick = { onDone(false) })
    }
}

/** Skill em uso, com a opção de seguir sem ela, ou o atalho para retomar a entrevista pausada. */
@Composable
fun ActiveSkillBar(
    session: ChatSession,
    host: SkillHost,
    onCustomizeSection: (() -> Unit)? = null,
    onOpenInterview: () -> Unit,
) {
    val catalogState by host.skills.catalog.state.collectAsStateWithLifecycle()
    var removed by remember(session.id) { mutableStateOf<Pair<String, Boolean>?>(null) }
    val ref = session.skill
    val interview = session.interview
    if (ref != null) {
        val skill = host.skills.catalog.find(ref.id)
        val resolution = remember(ref, session.skillPinned, catalogState) {
            host.skills.catalog.resolve(ref, session.skillPinned)
        }
        val name = skill?.let { skillName(it) } ?: ref.id
        val needsChoice = interview == null &&
            (resolution is SkillResolution.Changed || resolution is SkillResolution.UnknownVersion)
        var showVersionChoice by remember(session.id, ref, resolution) {
            mutableStateOf(needsChoice)
        }
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            SkillBarRow {
                LensChip(
                    label = if (session.skillOnce) stringResource(R.string.skill_chip_once, name) else name,
                    icon = skill?.let { skillIcon(it) },
                    onRemove = {
                        val once = session.skillOnce
                        val done = if (interview == null) host.skills.stopGuiding(session.id) else host.skills.leave(session.id)
                        if (done && interview == null) removed = ref.id to once
                    },
                    removeContentDescription = stringResource(R.string.skill_chip_remove, name),
                )
                if (session.skillPinned) {
                    LensCaption(stringResource(R.string.skill_version_pinned_badge, ref.version))
                }
                if (onCustomizeSection != null && host.skills.canCustomizeSection(session)) {
                    QuietButton(R.string.section_customize_action, onCustomizeSection)
                }
                if (interview != null) QuietButton(R.string.interview_back, onOpenInterview)
                if (needsChoice && !showVersionChoice) {
                    QuietButton(R.string.skill_version_choose) { showVersionChoice = true }
                }
            }
            // O cartão tem texto e botões: precisa da largura toda, abaixo do nome da skill.
            if (needsChoice && showVersionChoice) {
                SkillVersionChoiceCard(
                    session = session,
                    resolution = resolution,
                    host = host,
                    onDismiss = { showVersionChoice = false },
                )
            }
        }
        return
    }
    val last = removed
    SkillBarRow {
        when {
            interview != null -> {
                LensCaption(stringResource(R.string.interview_paused_short))
                QuietButton(R.string.interview_resume) { if (host.skills.resume(session.id)) onOpenInterview() }
            }
            last != null -> {
                LensCaption(stringResource(R.string.skill_removed))
                QuietButton(R.string.action_undo) { if (host.skills.guide(session.id, last.first, last.second)) removed = null }
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun SkillBarRow(content: @Composable () -> Unit) {
    FlowRow(
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        itemVerticalAlignment = Alignment.CenterVertically,
    ) { content() }
}
