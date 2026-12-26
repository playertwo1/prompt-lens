package io.github.playertwo1.promptlens.ui.agent

import androidx.activity.ComponentActivity
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextReplacement
import androidx.test.ext.junit.runners.AndroidJUnit4
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.FakeAgent
import io.github.playertwo1.promptlens.agent.ProviderRegistry
import io.github.playertwo1.promptlens.agent.SessionStore
import io.github.playertwo1.promptlens.library.LibraryFile
import io.github.playertwo1.promptlens.skills.BuiltInSkills
import io.github.playertwo1.promptlens.skills.SkillCatalog
import io.github.playertwo1.promptlens.skills.SkillRuntime
import io.github.playertwo1.promptlens.skills.SkillSectionStore
import io.github.playertwo1.promptlens.skills.SkillSessions
import io.github.playertwo1.promptlens.ui.skills.SkillHost
import io.github.playertwo1.promptlens.ui.skills.SkillSectionCustomizationPanel
import io.github.playertwo1.promptlens.ui.theme.PromptLensTheme
import io.github.playertwo1.promptlens.ui.theme.ThemeMode
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.runBlocking
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/** Fluxo de tela S16: Personalizar saída exibe base, trecho local e resultado, com Salvar e Restaurar original. */
@RunWith(AndroidJUnit4::class)
class SkillSectionsFlowTest {

    @get:Rule
    val rule = createAndroidComposeRule<ComponentActivity>()

    private fun str(id: Int): String = rule.activity.getString(id)

    private class MemoryFile : LibraryFile {
        var bytes: ByteArray? = null
        override fun read(): ByteArray? = bytes
        override fun write(bytes: ByteArray) {
            this.bytes = bytes
        }
        override fun quarantine(): Boolean = false
    }

    @Test
    fun sectionCustomizationShowsBaseLocalResultAndSavesOrRestores() {
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
        val agent = FakeAgent()
        val catalog = SkillCatalog(MemoryFile())
        val sections = SkillSectionStore(MemoryFile())
        runBlocking {
            catalog.load()
            sections.load()
        }
        val store = SessionStore(
            scope = scope,
            adapters = listOf(agent),
            skills = SkillRuntime(catalog, mask = { it }, sections = sections),
        )
        val sessions = SkillSessions(store, catalog, sections)
        val host = SkillHost(sessions, openCatalog = {}, useInEditor = {}, saveToLibrary = { _, _ -> true })
        val plan = BuiltInSkills.all.first { it.id == BuiltInSkills.PLAN }
        val sessionId = store.createSession(
            account = AccountRef(ProviderRegistry.SIMULATED_PROVIDER_ID, FakeAgent.ACCOUNT_ID),
            modelId = "simulado-padrao",
            modelName = "Simulado",
            projectId = "local:alpha",
            projectName = "Alpha",
        )!!
        store.setSkill(sessionId, plan.ref)
        val session = store.sessions.value.first { it.id == sessionId }

        rule.setContent {
            PromptLensTheme(mode = ThemeMode.System) {
                SkillSectionCustomizationPanel(
                    session = session,
                    host = host,
                    onClose = {},
                )
            }
        }

        rule.onNodeWithText(str(R.string.section_editor_base_title)).assertIsDisplayed()
        rule.onNodeWithText(str(R.string.section_editor_local_title)).assertIsDisplayed()
        rule.onNodeWithText(str(R.string.section_editor_result_title)).assertIsDisplayed()

        rule.onNode(hasSetTextAction()).performTextReplacement("Seções: Resumo e Entregas curtas.")
        rule.onNodeWithTag("section_result_preview").assertIsDisplayed()
        rule.onNodeWithText(str(R.string.section_editor_save)).performClick()
        rule.onNodeWithText(str(R.string.section_editor_restore)).performClick()
    }
}
