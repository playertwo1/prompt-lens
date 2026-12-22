package io.github.playertwo1.promptlens.ui.agent

import android.text.format.DateFormat
import androidx.compose.runtime.Composable
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.agent.ChatMessage
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.temporal.ChronoUnit
import java.util.Date

/** Período de uma conversa ou mensagem em relação a hoje. */
internal enum class DayGroup(val label: Int) {
    Today(R.string.day_today),
    Yesterday(R.string.day_yesterday),
    ThisWeek(R.string.day_this_week),
    Older(R.string.day_older),
}

/** "Esta semana" cobre os últimos seis dias, para o nome do dia nunca ser ambíguo. */
internal fun dayGroup(at: Long, now: Long, zone: ZoneId = ZoneId.systemDefault()): DayGroup {
    val day = Instant.ofEpochMilli(at).atZone(zone).toLocalDate()
    val today = Instant.ofEpochMilli(now).atZone(zone).toLocalDate()
    val days = ChronoUnit.DAYS.between(day, today)
    return when {
        days <= 0 -> DayGroup.Today
        days == 1L -> DayGroup.Yesterday
        days <= 6 -> DayGroup.ThisWeek
        else -> DayGroup.Older
    }
}

private const val HEADER_GAP_MS = 30 * 60_000L

/** Marca de tempo no começo, na troca de dia e depois de uma pausa longa; não em toda mensagem. */
internal fun needsTimeHeader(previous: ChatMessage?, message: ChatMessage, zone: ZoneId = ZoneId.systemDefault()): Boolean {
    if (message.createdAt <= 0L) return false
    if (previous == null || previous.createdAt <= 0L) return true
    val before = Instant.ofEpochMilli(previous.createdAt).atZone(zone).toLocalDate()
    val current = Instant.ofEpochMilli(message.createdAt).atZone(zone).toLocalDate()
    return before != current || message.createdAt - previous.createdAt >= HEADER_GAP_MS
}

@Composable
internal fun clockTime(at: Long): String = DateFormat.getTimeFormat(LocalContext.current).format(Date(at))

/** Dia por extenso: Hoje, Ontem, nome do dia na última semana ou data curta. */
@Composable
internal fun dayName(at: Long, now: Long): String {
    val locale = LocalConfiguration.current.locales[0]
    return when (dayGroup(at, now)) {
        DayGroup.Today -> stringResource(R.string.day_today)
        DayGroup.Yesterday -> stringResource(R.string.day_yesterday)
        DayGroup.ThisWeek -> DateTimeFormatter.ofPattern("EEEE", locale).format(Instant.ofEpochMilli(at).atZone(ZoneId.systemDefault()))
        DayGroup.Older -> DateTimeFormatter.ofPattern(DateFormat.getBestDateTimePattern(locale, "dMMMyyyy"), locale)
            .format(Instant.ofEpochMilli(at).atZone(ZoneId.systemDefault()))
    }
}
