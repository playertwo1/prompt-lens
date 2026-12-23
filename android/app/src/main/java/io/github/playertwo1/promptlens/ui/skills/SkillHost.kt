package io.github.playertwo1.promptlens.ui.skills

import androidx.annotation.DrawableRes
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.skills.BuiltInSkills
import io.github.playertwo1.promptlens.skills.Skill
import io.github.playertwo1.promptlens.skills.SkillSessions
import io.github.playertwo1.promptlens.ui.theme.LensTheme

/** O que as telas de skill podem fazer. O app e o balão fornecem o seu; sem ele, as entradas não aparecem. */
class SkillHost(
    val skills: SkillSessions,
    val openCatalog: () -> Unit,
    val useInEditor: (String) -> Unit,
    /** Título e texto. Falso quando a biblioteca não pôde ser alterada. */
    val saveToLibrary: (String, String) -> Boolean,
)

val LocalSkillHost = staticCompositionLocalOf<SkillHost?> { null }

@Composable
internal fun skillName(skill: Skill): String = when (skill.id) {
    BuiltInSkills.QUESTIONNAIRE -> stringResource(R.string.skill_questionnaire)
    BuiltInSkills.GRILL_ME -> stringResource(R.string.skill_grill_me)
    BuiltInSkills.BRAINSTORM -> stringResource(R.string.skill_brainstorm)
    BuiltInSkills.ASSESS -> stringResource(R.string.skill_assess)
    BuiltInSkills.INVESTIGATE_BUG -> stringResource(R.string.skill_investigate_bug)
    BuiltInSkills.PLAN -> stringResource(R.string.skill_plan)
    BuiltInSkills.REVIEW -> stringResource(R.string.skill_review)
    BuiltInSkills.QUALITY_REVIEW -> stringResource(R.string.skill_quality_review)
    else -> skill.name
}

@Composable
internal fun skillDescription(skill: Skill): String = when (skill.id) {
    BuiltInSkills.QUESTIONNAIRE -> stringResource(R.string.skill_questionnaire_detail)
    BuiltInSkills.GRILL_ME -> stringResource(R.string.skill_grill_me_detail)
    BuiltInSkills.BRAINSTORM -> stringResource(R.string.skill_brainstorm_detail)
    BuiltInSkills.ASSESS -> stringResource(R.string.skill_assess_detail)
    BuiltInSkills.INVESTIGATE_BUG -> stringResource(R.string.skill_investigate_bug_detail)
    BuiltInSkills.PLAN -> stringResource(R.string.skill_plan_detail)
    BuiltInSkills.REVIEW -> stringResource(R.string.skill_review_detail)
    BuiltInSkills.QUALITY_REVIEW -> stringResource(R.string.skill_quality_review_detail)
    else -> skill.description
}

@DrawableRes
internal fun skillIcon(skill: Skill): Int = when (skill.id) {
    BuiltInSkills.QUESTIONNAIRE -> R.drawable.ic_nav_chat
    BuiltInSkills.GRILL_ME -> R.drawable.ic_search
    BuiltInSkills.BRAINSTORM -> R.drawable.ic_spark
    BuiltInSkills.ASSESS -> R.drawable.ic_spark
    BuiltInSkills.INVESTIGATE_BUG -> R.drawable.ic_search
    BuiltInSkills.PLAN -> R.drawable.ic_grid
    BuiltInSkills.REVIEW -> R.drawable.ic_eye
    BuiltInSkills.QUALITY_REVIEW -> R.drawable.ic_check
    else -> R.drawable.ic_file
}

/** Texto ou escolha em edição. Em sessão privada não entra no estado salvo, que o sistema grava em disco. */
@Composable
internal fun <T : Any> rememberDraft(isPrivate: Boolean, vararg keys: Any?, initial: () -> T): MutableState<T> =
    if (isPrivate) {
        remember(*keys) { mutableStateOf(initial()) }
    } else {
        rememberSaveable(*keys) { mutableStateOf(initial()) }
    }

@Composable
internal fun SkillTextField(
    value: String,
    onValueChange: (String) -> Unit,
    label: String,
    modifier: Modifier = Modifier,
    minLines: Int = 1,
    maxLines: Int = 6,
) {
    val colors = LensTheme.colors
    OutlinedTextField(
        value = value,
        onValueChange = onValueChange,
        modifier = modifier.fillMaxWidth(),
        minLines = minLines,
        maxLines = maxLines,
        shape = RoundedCornerShape(16.dp),
        label = { Text(text = label, style = LensTheme.type.caption) },
        textStyle = LensTheme.type.body.copy(color = colors.text),
        keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences),
        colors = OutlinedTextFieldDefaults.colors(
            focusedBorderColor = colors.accent,
            unfocusedBorderColor = colors.divider,
            focusedContainerColor = colors.surface,
            unfocusedContainerColor = colors.surface,
            focusedLabelColor = colors.accent,
            unfocusedLabelColor = colors.textSecondary,
            cursorColor = colors.accent,
        ),
    )
}
