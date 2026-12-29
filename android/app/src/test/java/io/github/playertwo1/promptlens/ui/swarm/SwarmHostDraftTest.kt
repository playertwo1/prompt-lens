package io.github.playertwo1.promptlens.ui.swarm

import io.github.playertwo1.promptlens.editor.Attachment
import io.github.playertwo1.promptlens.editor.AttachmentKind
import io.github.playertwo1.promptlens.swarm.SwarmContext
import io.github.playertwo1.promptlens.swarm.SwarmMode
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SwarmHostDraftTest {

    @Test
    fun standaloneDraftCreatesEmptyGoalWithActiveProjectContext() {
        val draft = newStandaloneDraft(
            id = "plan-1",
            projectName = "PromptLens",
            projectId = "proj-1",
        )
        assertEquals("plan-1", draft.plan.id)
        assertEquals("", draft.plan.goal)
        assertEquals(SwarmMode.Parallel, draft.plan.mode)
        assertTrue(draft.plan.context.isEmpty())
        assertTrue(draft.plan.tasks.isEmpty())
        assertEquals("PromptLens", draft.plan.projectName)
        assertEquals("proj-1", draft.plan.projectId)
        assertNull(draft.originAccount)
        assertFalse(draft.isPrivate)
    }

    @Test
    fun standaloneDraftSeedTracksActiveProject() {
        assertEquals("standalone|null", standaloneDraftSeed(null))
        assertEquals("standalone|proj-1", standaloneDraftSeed("proj-1"))
        assertNotEquals(standaloneDraftSeed("proj-1"), standaloneDraftSeed("proj-2"))
    }

    @Test
    fun newDraftEvaluatesContextOfOncePerAttachment() {
        val attachments = listOf(
            Attachment(id = "a1", name = "ok1.txt", kind = AttachmentKind.File, text = "hello"),
            Attachment(id = "a2", name = "secret.env", kind = AttachmentKind.File, text = "API_KEY=123"),
            Attachment(id = "a3", name = "ok2.md", kind = AttachmentKind.File, text = "notes"),
        )
        val calls = mutableListOf<String>()
        val draft = newDraft(
            id = "plan-2",
            goal = "Ship",
            context = emptyList(),
            attachments = attachments,
            projectName = "PromptLens",
            projectId = "proj-1",
            contextOf = { att ->
                calls.add(att.name)
                if (att.name == "secret.env") {
                    null
                } else {
                    SwarmContext(id = att.id, name = att.name, text = att.text)
                }
            },
        )
        assertEquals(listOf("ok1.txt", "secret.env", "ok2.md"), calls)
        assertEquals(listOf("ok1.txt", "ok2.md"), draft.plan.context.map { it.name })
        assertEquals(listOf("secret.env"), draft.leftOut)
    }
}
