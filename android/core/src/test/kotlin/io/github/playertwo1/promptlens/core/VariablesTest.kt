package io.github.playertwo1.promptlens.core

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class VariablesTest {
    @Test
    fun pipeModifiersTransformValuesInOrder() {
        val vars = Variables(clipboard = "  Hello World!  ")

        assertEquals("HELLO WORLD!", expand("{{clipboard | trim | uppercase}}", vars))
        assertEquals("hello world!", expand("{{clipboard | trim | lowercase}}", vars))
        assertEquals("Hello%20World%21", expand("{{clipboard | trim | percent-encode}}", vars))
    }

    @Test
    fun dateOffsetsAndCustomFormatsWorkAcrossBoundaries() {
        val vars = Variables(date = "2024-02-28", time = "09:30", datetime = "2024-02-28 09:30")

        assertEquals("2024-02-29", expand("""{{date offset="+1d"}}""", vars))
        assertEquals("2024-03-01", expand("""{{date offset="+2d"}}""", vars))
        assertEquals("28/02/2024", expand("""{{date format="%d/%m/%Y"}}""", vars))
        assertEquals("01/03/2024", expand("""{{date offset="+2d" format="%d/%m/%Y"}}""", vars))
    }

    @Test
    fun uuidAndDayResolveWithoutErrors() {
        val vars = Variables(date = "2026-04-20")

        val uuid = expand("{{uuid}}", vars)
        assertTrue(uuid.matches(Regex("[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}")))
        assertEquals("Monday", expand("{{day}}", vars))
        assertEquals("MONDAY", expand("{{day | uppercase}}", vars))
    }

    @Test
    fun unknownModifiersKeepMarkerLiteralAndMissingVariablesDetectsParameterizedTokens() {
        val empty = Variables()
        val full = Variables(clipboard = "hi", date = "2026-04-20")

        assertEquals("{{clipboard | nope}}", expand("{{clipboard | nope}}", full))
        assertEquals(
            listOf("date", "clipboard"),
            missingVariables("""{{date offset="+1d"}} {{clipboard | uppercase}}""", empty).map { it.name },
        )
        assertEquals(
            emptyList<String>(),
            missingVariables("""{{uuid}} {{date offset="+1d"}}""", full).map { it.name },
        )
    }

    @Test
    fun extremeDateOffsetsDoNotThrowAndPreserveLiteralMarker() {
        val vars = Variables(date = "2026-04-20", datetime = "2026-04-20 10:00")

        val hugeDays = """{{date offset="+999999999999999d"}}"""
        val hugeWeeks = """{{date offset="+999999999999999999w"}}"""
        val hugeYears = """{{date offset="+99999999y"}}"""
        val negativeOutOfRange = """{{date offset="-3000y"}}"""
        val hugeDatetime = """{{datetime offset="+999999999999d"}}"""

        assertEquals(hugeDays, expand(hugeDays, vars))
        assertEquals(hugeWeeks, expand(hugeWeeks, vars))
        assertEquals(hugeYears, expand(hugeYears, vars))
        assertEquals(negativeOutOfRange, expand(negativeOutOfRange, vars))
        assertEquals(hugeDatetime, expand(hugeDatetime, vars))
    }

    @Test
    fun malformedBaseDateAndLeapYearOffsetsHandleGracefully() {
        val badVars = Variables(date = "not-a-date")
        assertEquals("""{{date offset="+1d"}}""", expand("""{{date offset="+1d"}}""", badVars))

        val leapVars = Variables(date = "2024-02-29")
        assertEquals("2025-02-28", expand("""{{date offset="+1y"}}""", leapVars))
    }
}
