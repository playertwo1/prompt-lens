package io.github.playertwo1.promptlens.github

import io.github.playertwo1.promptlens.agent.LoginFlow
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import okhttp3.OkHttpClient
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File
import javax.xml.parsers.DocumentBuilderFactory

class GitHubOAuthConfigTest {

    @get:Rule
    val tempFolder = TemporaryFolder()

    @Test
    fun `resolveOAuthClientId prioritizes valid saved value over BuildConfig`() {
        assertEquals("custom_id", resolveOAuthClientId("custom_id", "build_id"))
        assertEquals("custom_id", resolveOAuthClientId("  custom_id  ", "build_id"))
    }

    @Test
    fun `resolveOAuthClientId falls back to BuildConfig when saved is empty or invalid`() {
        assertEquals("build_id", resolveOAuthClientId(null, "build_id"))
        assertEquals("build_id", resolveOAuthClientId("", "build_id"))
        assertEquals("build_id", resolveOAuthClientId("   ", "build_id"))
        assertEquals("build_id", resolveOAuthClientId("bad id with spaces", "build_id"))
        assertEquals("build_id", resolveOAuthClientId("  ", "  build_id  "))
    }

    @Test
    fun `resolveOAuthClientId returns empty when both saved and BuildConfig are empty or invalid`() {
        assertEquals("", resolveOAuthClientId(null, ""))
        assertEquals("", resolveOAuthClientId("", "   "))
        assertEquals("", resolveOAuthClientId("has space", "also space"))
    }

    @Test
    fun `isValidOAuthClientId rejects blank and internal whitespace`() {
        assertTrue(isValidOAuthClientId("Ov23liAbCdEf1234"))
        assertTrue(isValidOAuthClientId("  Iv1.abc123  "))
        assertFalse(isValidOAuthClientId(null))
        assertFalse(isValidOAuthClientId(""))
        assertFalse(isValidOAuthClientId("   "))
        assertFalse(isValidOAuthClientId("id with space"))
        assertFalse(isValidOAuthClientId("id\twith\ttab"))
        assertFalse(isValidOAuthClientId("id\nwith\nnewline"))
    }

    @Test
    fun `repository save and clear custom client id updates state and store immediately`() {
        val store = InMemoryGitHubOAuthClientIdStore()
        val repo = createRepository(buildConfigClientId = "build_default", store = store)

        assertFalse(repo.customOAuthClientId.value.isNotEmpty())
        assertEquals("build_default", repo.effectiveOAuthClientId)
        assertTrue(repo.isDeviceFlowConfigured)

        assertTrue(repo.saveCustomOAuthClientId("  Ov23liCustom  "))
        assertEquals("Ov23liCustom", repo.customOAuthClientId.value)
        assertEquals("Ov23liCustom", repo.effectiveOAuthClientId)
        assertEquals("Ov23liCustom", store.load())
        assertTrue(repo.isDeviceFlowConfigured)

        assertFalse(repo.saveCustomOAuthClientId("invalid id"))
        assertEquals("Ov23liCustom", repo.customOAuthClientId.value)
        assertEquals("Ov23liCustom", store.load())

        repo.clearCustomOAuthClientId()
        assertEquals("", repo.customOAuthClientId.value)
        assertNull(store.load())
        assertEquals("build_default", repo.effectiveOAuthClientId)
        assertTrue(repo.isDeviceFlowConfigured)
    }

    @Test
    fun `repository preserves disabled device flow when both saved and BuildConfig are empty`() {
        val store = InMemoryGitHubOAuthClientIdStore()
        val repo = createRepository(buildConfigClientId = "", store = store)

        assertFalse(repo.isDeviceFlowConfigured)
        assertEquals("", repo.effectiveOAuthClientId)

        assertTrue(repo.saveCustomOAuthClientId("Ov23liEnabled"))
        assertTrue(repo.isDeviceFlowConfigured)
        assertEquals("Ov23liEnabled", repo.effectiveOAuthClientId)

        // Saving blank clears custom value and restores disabled state
        assertTrue(repo.saveCustomOAuthClientId("   "))
        assertFalse(repo.isDeviceFlowConfigured)
        assertEquals("", repo.effectiveOAuthClientId)
        assertNull(store.load())
    }

    @Test
    fun `controller delegates custom client id save and clear`() {
        val store = InMemoryGitHubOAuthClientIdStore()
        val repo = createRepository(buildConfigClientId = "", store = store)
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined)
        try {
            val controller = GitHubController(repo, scope)
            assertFalse(controller.isDeviceFlowConfigured)

            assertTrue(controller.saveCustomOAuthClientId("Iv1.controller"))
            assertTrue(controller.isDeviceFlowConfigured)
            assertEquals("Iv1.controller", controller.customOAuthClientId.value)

            controller.clearCustomOAuthClientId()
            assertFalse(controller.isDeviceFlowConfigured)
            assertEquals("", controller.customOAuthClientId.value)
        } finally {
            scope.cancel()
        }
    }

    @Test
    fun `direct GitHub auth guide links are exact HTTPS URLs`() {
        assertEquals(
            "https://github.com/settings/personal-access-tokens/new",
            GitHubAuthLinks.FINE_GRAINED_PAT_URL,
        )
        assertEquals(
            "https://github.com/settings/applications/new",
            GitHubAuthLinks.OAUTH_APP_URL,
        )
        assertTrue(LoginFlow.isAllowedLoginUrl(GitHubAuthLinks.FINE_GRAINED_PAT_URL))
        assertTrue(LoginFlow.isAllowedLoginUrl(GitHubAuthLinks.OAUTH_APP_URL))
    }

    @Test
    fun `pt and en string resources include complete auth guide and client id copy`() {
        val expectedKeys = listOf(
            "github_guide_title",
            "github_guide_show",
            "github_guide_hide",
            "github_guide_pat_title",
            "github_guide_pat_steps",
            "github_guide_pat_link",
            "github_guide_oauth_title",
            "github_guide_oauth_steps",
            "github_guide_oauth_link",
            "github_client_id_label",
            "github_client_id_hint",
            "github_client_id_save",
            "github_client_id_clear",
            "github_client_id_saved",
            "github_client_id_cleared",
            "github_client_id_invalid",
            "github_client_id_active_custom",
            "github_client_id_active_default",
            "github_guide_link_invalid",
        )

        val pt = loadStringsXml("src/main/res/values/strings.xml")
        val en = loadStringsXml("src/main/res/values-en/strings.xml")

        for (strings in listOf(pt, en)) {
            expectedKeys.forEach { key ->
                assertTrue("Missing string resource: $key", !strings[key].isNullOrBlank())
            }
            val patSteps = strings.getValue("github_guide_pat_steps")
            assertTrue(patSteps.contains("Only select repositories"))
            assertTrue(patSteps.contains("Contents"))
            assertTrue(patSteps.contains("Read-only"))
            assertTrue(patSteps.contains("Read and write"))

            val oauthSteps = strings.getValue("github_guide_oauth_steps")
            assertTrue(oauthSteps.contains("Enable Device Flow"))
            assertTrue(oauthSteps.contains("Client ID"))
        }
    }

    private fun createRepository(
        buildConfigClientId: String,
        store: GitHubOAuthClientIdStore,
    ): GitHubRepository = GitHubRepository(
        accountStore = GitHubAccountStore(InMemoryGitHubTokenStorage()),
        api = OkHttpGitHubApiClient(client = OkHttpClient()),
        cache = GitHubProjectCache(tempFolder.newFolder("gh_oauth_cache_${System.nanoTime()}")),
        oauthClientId = buildConfigClientId,
        oauthClientIdStore = store,
    )

    private fun loadStringsXml(relativePath: String): Map<String, String> {
        val file = File(relativePath).takeIf { it.exists() }
            ?: File("app/$relativePath").takeIf { it.exists() }
            ?: error("Could not find $relativePath from ${File(".").absolutePath}")
        val doc = DocumentBuilderFactory.newInstance().newDocumentBuilder().parse(file)
        val nodes = doc.getElementsByTagName("string")
        val result = mutableMapOf<String, String>()
        for (i in 0 until nodes.length) {
            val node = nodes.item(i)
            val name = node.attributes?.getNamedItem("name")?.nodeValue ?: continue
            result[name] = node.textContent.orEmpty()
        }
        return result
    }
}
