package io.github.playertwo1.promptlens.ui.theme

import androidx.compose.runtime.Immutable
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.sp
import io.github.playertwo1.promptlens.R

/** Inter em subconjunto latino (Normal, SemiBold e Bold) para manter pesos idênticos com menor pegada. */
private val InterFamily = FontFamily(
    Font(R.font.inter_regular, FontWeight.Normal),
    Font(R.font.inter_semibold, FontWeight.SemiBold),
    Font(R.font.inter_bold, FontWeight.Bold),
)

/** Familjen Grotesk SemiBold, em subconjunto latino: só títulos e o nome do app. */
private val FamiljenFamily = FontFamily(
    Font(R.font.familjen_grotesk_semibold, FontWeight.SemiBold),
)

/** JetBrains Mono variável; a instância padrão (400) é a usada pelo app. */
private val JetBrainsMonoFamily = FontFamily(
    Font(R.font.jetbrains_mono, FontWeight.Normal),
)

/** Escala tipográfica em sp. Cada estilo registra tamanho e entrelinha da proposta. */
@Immutable
data class LensType(
    val title: TextStyle,
    val appName: TextStyle,
    val sectionTitle: TextStyle = DefaultSectionTitle,
    val editor: TextStyle,
    val body: TextStyle,
    val action: TextStyle,
    val caption: TextStyle,
    val code: TextStyle,
)

private val DefaultSectionTitle = TextStyle(
    fontFamily = InterFamily,
    fontWeight = FontWeight.SemiBold,
    fontSize = 17.sp,
    lineHeight = 23.sp,
    letterSpacing = (-0.3).sp,
)

val DefaultLensType = LensType(
    // Títulos com letter-spacing negativo (-0,6 px em 28 sp).
    title = TextStyle(
        fontFamily = FamiljenFamily,
        fontWeight = FontWeight.SemiBold,
        fontSize = 28.sp,
        lineHeight = 33.sp,
        letterSpacing = (-0.6).sp,
    ),
    appName = TextStyle(fontFamily = FamiljenFamily, fontWeight = FontWeight.SemiBold, fontSize = 19.sp, lineHeight = 26.sp),
    sectionTitle = DefaultSectionTitle,
    editor = TextStyle(fontFamily = InterFamily, fontWeight = FontWeight.Normal, fontSize = 18.sp, lineHeight = 27.sp),
    body = TextStyle(fontFamily = InterFamily, fontWeight = FontWeight.Normal, fontSize = 15.sp, lineHeight = 22.sp),
    action = TextStyle(fontFamily = InterFamily, fontWeight = FontWeight.SemiBold, fontSize = 15.sp, lineHeight = 22.sp),
    caption = TextStyle(fontFamily = InterFamily, fontWeight = FontWeight.Normal, fontSize = 13.sp, lineHeight = 18.sp),
    code = TextStyle(fontFamily = JetBrainsMonoFamily, fontWeight = FontWeight.Normal, fontSize = 13.sp, lineHeight = 23.sp),
)
