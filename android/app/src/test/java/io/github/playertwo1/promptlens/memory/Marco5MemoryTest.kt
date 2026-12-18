package io.github.playertwo1.promptlens.memory

import java.nio.file.Files
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class Marco5MemoryTest {

    @Test
    fun a4d_projectIsolation_separatesEntriesByProjectIdAndNoProject() {
        val tempDir = Files.createTempDirectory("marco5-isolation").toFile()
        try {
            var now = 1_000_000L
            val store = LocalMemoryStore(storageDir = tempDir, clock = { now })

            store.save(
                id = "m1",
                title = "Auth flow",
                content = "Use OAuth2 PKCE",
                projectId = "proj-alpha",
            )
            now += 100
            store.save(
                id = "m2",
                title = "Auth flow",
                content = "Use local PIN",
                projectId = "proj-beta",
            )
            now += 100
            store.save(
                id = "m3",
                title = "General note",
                content = "Auth checklist",
                projectId = MemoryEntry.NO_PROJECT,
            )

            val alphaResults = store.search(MemorySearchQuery(term = "Auth", projectId = "proj-alpha"))
            assertEquals(1, alphaResults.size)
            assertEquals("m1", alphaResults.first().id)

            val betaResults = store.search(MemorySearchQuery(term = "Auth", projectId = "proj-beta"))
            assertEquals(1, betaResults.size)
            assertEquals("m2", betaResults.first().id)

            val noProjectResults = store.search(
                MemorySearchQuery(term = "Auth", projectId = MemoryEntry.NO_PROJECT)
            )
            assertEquals(1, noProjectResults.size)
            assertEquals("m3", noProjectResults.first().id)
        } finally {
            tempDir.deleteRecursively()
        }
    }

    @Test
    fun a4d_localSearch_matchesTitleAndContentLocally() {
        val store = LocalMemoryStore(storageDir = null, clock = { 10_000L })
        store.save(
            id = "s1",
            title = "Compose navigation",
            content = "Use single-activity host",
            projectId = "proj-1",
            type = MemoryItemType.DECISION,
        )
        store.save(
            id = "s2",
            title = "Room migration",
            content = "Add index on projectId",
            projectId = "proj-1",
            type = MemoryItemType.TASK,
        )

        val byTitle = store.search(MemorySearchQuery(term = "navigation", projectId = "proj-1"))
        assertEquals(listOf("s1"), byTitle.map { it.id })

        val byContent = store.search(MemorySearchQuery(term = "projectId", projectId = "proj-1"))
        assertEquals(listOf("s2"), byContent.map { it.id })
    }

    @Test
    fun a4d_privateMode_neverWritesToDiskAndClearsOnEnd() {
        val tempDir = Files.createTempDirectory("marco5-private").toFile()
        try {
            val store = LocalMemoryStore(storageDir = tempDir, clock = { 50_000L })
            store.privateMode = true

            store.save(
                id = "priv-1",
                title = "Secretive draft",
                content = "Private session marker xyz",
                projectId = "proj-1",
                pinned = true,
            )

            assertEquals(1, store.countAll())
            val diskFile = tempDir.resolve("memory_store.json")
            assertFalse("Private mode must not write memory_store.json", diskFile.exists())

            store.endPrivateSession()
            assertFalse(store.privateMode)
            assertEquals(0, store.countAll())
            assertFalse(diskFile.exists())
        } finally {
            tempDir.deleteRecursively()
        }
    }

    @Test
    fun a4d_secretSanitization_redactsTokensAndCredentialsBeforePersisting() {
        val tempDir = Files.createTempDirectory("marco5-sanitize").toFile()
        try {
            val store = LocalMemoryStore(storageDir = tempDir, clock = { 100_000L })
            val saved = store.save(
                id = "sec-1",
                title = "Config with token=supersecretvalue123",
                content = "Authorization: Bearer eyJhbGciOiJIUzI1NiJ9.abc.def and sk-1234567890abcdef1234",
                projectId = "proj-sec",
            )

            assertFalse(saved.title.contains("supersecretvalue123"))
            assertFalse(saved.content.contains("eyJhbGciOiJIUzI1NiJ9"))
            assertFalse(saved.content.contains("sk-1234567890abcdef1234"))
            assertTrue(saved.content.contains("[REDACTED]"))

            val reloaded = LocalMemoryStore(storageDir = tempDir, clock = { 100_000L })
            val loaded = reloaded.search(MemorySearchQuery(projectId = "proj-sec")).first()
            assertFalse(loaded.content.contains("eyJhbGciOiJIUzI1NiJ9"))
            assertTrue(loaded.content.contains("[REDACTED]"))
        } finally {
            tempDir.deleteRecursively()
        }
    }

    @Test
    fun a4l_retentionExpiration_removesExpiredAndProtectsPinnedFavorites() {
        var now = 1_000_000_000L
        val dayMs = 86_400_000L
        val store = LocalMemoryStore(storageDir = null, clock = { now })
        store.retentionPolicy = RetentionPolicy.DAYS_7

        store.save(
            id = "expiring",
            title = "Temp note",
            content = "Should expire after 7 days",
            projectId = "proj-1",
            pinned = false,
        )
        store.save(
            id = "favorite",
            title = "Pinned decision",
            content = "Must survive automatic expiration",
            projectId = "proj-1",
            pinned = true,
        )

        now += 8 * dayMs
        val report = store.applyRetention(nowMs = now)

        assertEquals(1, report.removedCount)
        assertEquals(listOf("expiring"), report.removedIds)
        assertEquals(1, report.preservedPinnedCount)

        val remaining = store.search(MemorySearchQuery(projectId = "proj-1"))
        assertEquals(listOf("favorite"), remaining.map { it.id })
    }

    @Test
    fun a4l_selectiveCleanup_byProjectAndPeriod_respectsPreviewAndConfirmation() {
        var now = 10_000_000L
        val store = LocalMemoryStore(storageDir = null, clock = { now })
        store.retentionPolicy = RetentionPolicy.MANUAL

        store.save(id = "p1-old", title = "Old", content = "old", projectId = "proj-1")
        now += 5_000L
        store.save(id = "p1-new", title = "New", content = "new", projectId = "proj-1")
        store.save(id = "p2-old", title = "Other", content = "other", projectId = "proj-2")

        val preview = store.selectiveCleanup(
            projectId = "proj-1",
            olderThanMs = 10_002_000L,
            confirmed = false,
        )
        assertTrue(preview.previewOnly)
        assertEquals(1, preview.removedCount)
        assertEquals(3, store.countAll())

        val confirmed = store.selectiveCleanup(
            projectId = "proj-1",
            olderThanMs = 10_002_000L,
            confirmed = true,
        )
        assertFalse(confirmed.previewOnly)
        assertEquals(listOf("p1-old"), confirmed.removedIds)
        assertEquals(2, store.countAll())
    }

    @Test
    fun a4e_handoffSummary_sanitizesAndRequiresConfirmationAndPreservesSource() {
        val builder = HandoffSummaryBuilder()
        val preview = builder.buildPreview(
            sourceConversationId = "conv-123",
            sourceProvider = "codex",
            targetProvider = "claude",
            objective = "Fix login with token=secret_abc_123",
            decisions = listOf("Use Bearer ghp_1234567890123456789012345"),
            relevantFiles = listOf("Auth.kt", "unapproved_secret.env"),
            pendingTasks = listOf("Run unit tests"),
            unapprovedAttachments = listOf("unapproved_secret.env"),
        )

        assertFalse(preview.handoffPackage.objective.contains("secret_abc_123"))
        assertFalse(preview.handoffPackage.decisions.first().contains("ghp_1234567890123456789012345"))
        assertEquals(listOf("Auth.kt"), preview.handoffPackage.relevantFiles)

        var dispatchedCount = 0
        val blocked = builder.dispatch(preview, confirmed = false) {
            dispatchedCount++
        }
        assertFalse(blocked.sent)
        assertNull(blocked.handoffPackage)
        assertTrue(blocked.sourcePreserved)
        assertEquals(0, dispatchedCount)

        val sent = builder.dispatch(preview, confirmed = true) {
            dispatchedCount++
        }
        assertTrue(sent.sent)
        assertTrue(sent.sourcePreserved)
        assertEquals(1, dispatchedCount)
    }
}
