package io.github.playertwo1.promptlens.ui.project

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onLast
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.project.ProjectRef
import io.github.playertwo1.promptlens.project.ProjectRepositoryState
import io.github.playertwo1.promptlens.ui.navigation.ProjetosContent
import io.github.playertwo1.promptlens.ui.theme.PromptLensTheme
import io.github.playertwo1.promptlens.ui.theme.ThemeMode
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class ProjectSelectorSectionTest {
    @get:Rule
    val rule = createComposeRule()

    private val context get() = InstrumentationRegistry.getInstrumentation().targetContext

    private fun str(id: Int): String = context.getString(id)

    private fun project(index: Int): ProjectRef = ProjectRef(
        id = "project-$index",
        name = "Projeto $index",
        treeUri = "content://example/tree/project-$index",
        lastAccessedAt = index.toLong(),
        accessible = true,
    )

    @Test
    fun activeProjectShowsBothButtonsWithPositiveWidthAndClickableCallbacks() {
        var openFolderClicks = 0
        var selectNoneClicks = 0

        rule.setContent {
            PromptLensTheme(mode = ThemeMode.Light) {
                Box(modifier = Modifier.width(412.dp)) {
                    ProjectSelectorSection(
                        state = ProjectRepositoryState(activeProject = project(1)),
                        onOpenFolder = { openFolderClicks++ },
                        onSelectNone = { selectNoneClicks++ },
                        onSelectRecent = {},
                        onForgetProject = {},
                    )
                }
            }
        }

        val openFolderNode = rule.onNode(hasText(str(R.string.project_open_folder)) and hasClickAction())
        val selectNoneNode = rule.onNode(hasText(str(R.string.project_none)) and hasClickAction())

        openFolderNode.assertIsDisplayed()
        selectNoneNode.assertIsDisplayed()

        val openBounds = openFolderNode.fetchSemanticsNode().boundsInRoot
        val noneBounds = selectNoneNode.fetchSemanticsNode().boundsInRoot
        assertTrue("Abrir pasta deve ter largura positiva: ${openBounds.width}", openBounds.width > 0f)
        assertTrue("Sem projeto deve ter largura positiva: ${noneBounds.width}", noneBounds.width > 0f)
        assertTrue(
            "Botões não devem se sobrepor horizontalmente nem verticalmente",
            openBounds.right <= noneBounds.left || openBounds.bottom <= noneBounds.top,
        )

        openFolderNode.performClick()
        selectNoneNode.performClick()
        assertEquals(1, openFolderClicks)
        assertEquals(1, selectNoneClicks)
    }

    @Test
    fun noActiveProjectKeepsOpenFolderFullWidthAndHidesClearButton() {
        var openFolderClicks = 0

        rule.setContent {
            PromptLensTheme(mode = ThemeMode.Light) {
                Box(modifier = Modifier.width(360.dp)) {
                    ProjectSelectorSection(
                        state = ProjectRepositoryState(activeProject = null),
                        onOpenFolder = { openFolderClicks++ },
                        onSelectNone = {},
                        onSelectRecent = {},
                        onForgetProject = {},
                    )
                }
            }
        }

        val openFolderNode = rule.onNode(hasText(str(R.string.project_open_folder)) and hasClickAction())
        openFolderNode.assertIsDisplayed()
        rule.onNode(hasText(str(R.string.project_none)) and hasClickAction()).assertDoesNotExist()

        val openBounds = openFolderNode.fetchSemanticsNode().boundsInRoot
        assertTrue("Abrir pasta deve ocupar largura cheia quando não há projeto ativo", openBounds.width > 0f)
        openFolderNode.performClick()
        assertEquals(1, openFolderClicks)
    }

    @Test
    fun narrowWidthAndLargeFontWrapActionButtonsCleanlyOntoTwoRows() {
        rule.setContent {
            val base = LocalDensity.current
            CompositionLocalProvider(LocalDensity provides Density(base.density, fontScale = 2.0f)) {
                PromptLensTheme(mode = ThemeMode.Light) {
                    Box(modifier = Modifier.width(320.dp)) {
                        ProjectSelectorSection(
                            state = ProjectRepositoryState(activeProject = project(1)),
                            onOpenFolder = {},
                            onSelectNone = {},
                            onSelectRecent = {},
                            onForgetProject = {},
                        )
                    }
                }
            }
        }

        val openFolderNode = rule.onNode(hasText(str(R.string.project_open_folder)) and hasClickAction())
        val selectNoneNode = rule.onNode(hasText(str(R.string.project_none)) and hasClickAction())

        openFolderNode.assertIsDisplayed()
        selectNoneNode.assertIsDisplayed()

        val openBounds = openFolderNode.fetchSemanticsNode().boundsInRoot
        val noneBounds = selectNoneNode.fetchSemanticsNode().boundsInRoot
        assertTrue("Abrir pasta deve ter largura positiva: ${openBounds.width}", openBounds.width > 0f)
        assertTrue("Sem projeto deve ter largura positiva: ${noneBounds.width}", noneBounds.width > 0f)
        assertTrue(
            "Sem projeto deve quebrar para a linha abaixo em tela estreita/fonte 200%: ${noneBounds.top} < ${openBounds.bottom}",
            noneBounds.top >= openBounds.bottom,
        )
    }

    @Test
    fun projetosContentShowsTitleAndScrollsLongRecentProjectsList() {
        val recents = (1..12).map { project(it) }
        var selectedRecentId: String? = null
        var forgottenProjectId: String? = null

        rule.setContent {
            PromptLensTheme(mode = ThemeMode.Light) {
                Box(modifier = Modifier.width(360.dp).height(420.dp)) {
                    ProjetosContent(
                        state = ProjectRepositoryState(
                            activeProject = recents.first(),
                            recentProjects = recents,
                        ),
                        onOpenFolder = {},
                        onSelectNone = {},
                        onSelectRecent = { selectedRecentId = it },
                        onForgetProject = { forgottenProjectId = it },
                    )
                }
            }
        }

        rule.onNodeWithText(str(R.string.area_projetos)).assertIsDisplayed()

        val lastProject = recents.last()
        rule.onNodeWithText(lastProject.name)
            .performScrollTo()
            .assertIsDisplayed()
            .performClick()
        assertEquals(lastProject.id, selectedRecentId)

        rule.onAllNodesWithText(str(R.string.project_forget))
            .onLast()
            .performScrollTo()
            .assertIsDisplayed()
            .performClick()
        assertEquals(lastProject.id, forgottenProjectId)
    }
}
