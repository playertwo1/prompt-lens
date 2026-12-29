package io.github.playertwo1.promptlens.core

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class QuickRevisionTest {

    @Test
    fun updateQuickPromptRecordsRevisionOnlyWhenTitleOrTextChanges() {
        val v1 = QuickPrompt(
            id = "p1",
            title = "Review",
            text = "Check diff",
            pinSlot = 1,
            updatedAt = 100L,
        )

        val unchanged = updateQuickPrompt(v1, "Review", "Check diff", 200L)
        assertTrue(unchanged.revisions.isEmpty())

        val v2 = updateQuickPrompt(unchanged, "Review", "Check diff and tests", 300L)
        assertEquals(
            listOf(QuickPromptRevision(savedAt = 200L, title = "Review", text = "Check diff")),
            v2.revisions,
        )

        val v3 = updateQuickPrompt(v2, "PR Review", "Check diff and tests", 400L)
        assertEquals(2, v3.revisions.size)
        assertEquals(QuickPromptRevision(savedAt = 300L, title = "Review", text = "Check diff and tests"), v3.revisions[1])
    }

    @Test
    fun sanitizeLibraryCapsRevisionsAndClipsFields() {
        val revisions = (1..25).map { i ->
            QuickPromptRevision(
                savedAt = i * 10L,
                title = if (i == 25) "T".repeat(MAX_QUICK_TITLE_CHARS + 10) else "Rev $i",
                text = if (i == 25) "X".repeat(MAX_QUICK_TEXT_CHARS + 20) else "Body $i",
            )
        }
        val prompt = QuickPrompt(
            id = "p1",
            title = "Current",
            text = "Current body",
            updatedAt = 999L,
            revisions = revisions,
        )
        val clean = sanitizeLibrary(QuickLibrary(prompts = listOf(prompt)))
        val kept = clean.prompts.single().revisions
        assertEquals(MAX_QUICK_REVISIONS, kept.size)
        assertEquals(60L, kept.first().savedAt)
        assertEquals(250L, kept.last().savedAt)
        assertEquals(MAX_QUICK_TITLE_CHARS, kept.last().title.codePointCount(0, kept.last().title.length))
        assertEquals(MAX_QUICK_TEXT_CHARS, kept.last().text.codePointCount(0, kept.last().text.length))
    }

    @Test
    fun restoreQuickRevisionIsNonDestructiveAndReversible() {
        val v1 = QuickPrompt(id = "p1", title = "V1", text = "First", updatedAt = 100L)
        val v2 = updateQuickPrompt(v1, "V2", "Second", 200L)

        val restored = restoreQuickRevision(v2, 0, 300L)
        assertNotNull(restored)
        assertEquals("V1", restored!!.title)
        assertEquals("First", restored.text)
        assertEquals(300L, restored.updatedAt)
        assertEquals(2, restored.revisions.size)
        assertEquals(QuickPromptRevision(savedAt = 200L, title = "V2", text = "Second"), restored.revisions[1])

        val undone = restoreQuickRevision(restored, 1, 400L)!!
        assertEquals("V2", undone.title)
        assertEquals("Second", undone.text)
        assertEquals(3, undone.revisions.size)
        assertEquals(QuickPromptRevision(savedAt = 300L, title = "V1", text = "First"), undone.revisions[2])

        assertNull(restoreQuickRevision(v1, 0, 500L))
    }

    @Test
    fun diffLinesMarksUnchangedRemovedAndAddedLines() {
        val diff = diffLines(
            before = "line 1\nold line\nline 3",
            after = "line 1\nnew line\nline 3\nline 4",
        )
        assertEquals(
            listOf(
                DiffLine(DiffLineKind.UNCHANGED, "line 1"),
                DiffLine(DiffLineKind.REMOVED, "old line"),
                DiffLine(DiffLineKind.ADDED, "new line"),
                DiffLine(DiffLineKind.UNCHANGED, "line 3"),
                DiffLine(DiffLineKind.ADDED, "line 4"),
            ),
            diff,
        )
    }

    @Test
    fun diffLinesHandlesCommonPrefixAndSuffixFastPath() {
        val base = (1..250).joinToString("\n") { "line $it" }
        val appended = "$base\n\nScope: Essential"
        val diff = diffLines(before = base, after = appended)
        assertEquals(252, diff.size)
        assertEquals(250, diff.count { it.kind == DiffLineKind.UNCHANGED })
        assertEquals(2, diff.count { it.kind == DiffLineKind.ADDED })
        assertEquals(0, diff.count { it.kind == DiffLineKind.REMOVED })
        assertEquals(DiffLine(DiffLineKind.ADDED, ""), diff[250])
        assertEquals(DiffLine(DiffLineKind.ADDED, "Scope: Essential"), diff[251])

        val identical = diffLines(before = base, after = base)
        assertEquals(250, identical.size)
        assertTrue(identical.all { it.kind == DiffLineKind.UNCHANGED })
    }
}
