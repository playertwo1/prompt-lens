package io.github.playertwo1.promptlens.ui.swarm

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
}
