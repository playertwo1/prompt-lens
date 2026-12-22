package io.github.playertwo1.promptlens.ui.agent

import io.github.playertwo1.promptlens.agent.AgentRole
import io.github.playertwo1.promptlens.agent.ChatMessage
import io.github.playertwo1.promptlens.agent.MessageState
import java.time.LocalDateTime
import java.time.ZoneId
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ConversationDatesTest {
    private val zone = ZoneId.of("America/Sao_Paulo")

    private fun at(day: Int, hour: Int, minute: Int = 0) =
        LocalDateTime.of(2026, 12, day, hour, minute).atZone(zone).toInstant().toEpochMilli()

    private fun message(at: Long) = ChatMessage("m$at", AgentRole.User, "x", MessageState.Completed, null, createdAt = at)

    @Test
    fun groupsFollowTheLocalCalendarNotTwentyFourHours() {
        val now = at(22, 0, 30)
        assertEquals(DayGroup.Today, dayGroup(at(22, 0, 1), now, zone))
        assertEquals(DayGroup.Yesterday, dayGroup(at(21, 23, 59), now, zone))
        assertEquals(DayGroup.ThisWeek, dayGroup(at(16, 12), now, zone))
        assertEquals(DayGroup.Older, dayGroup(at(15, 12), now, zone))
        assertEquals(DayGroup.Today, dayGroup(at(23, 1), now, zone))
    }

    @Test
    fun timeHeaderAppearsAtTheStartOnANewDayAndAfterAPause() {
        assertTrue(needsTimeHeader(null, message(at(22, 9)), zone))
        assertFalse(needsTimeHeader(message(at(22, 9)), message(at(22, 9, 29)), zone))
        assertTrue(needsTimeHeader(message(at(22, 9)), message(at(22, 9, 30)), zone))
        assertTrue(needsTimeHeader(message(at(21, 23, 59)), message(at(22, 0, 1)), zone))
        assertFalse(needsTimeHeader(null, message(0), zone))
    }
}
