package io.github.playertwo1.promptlens.navigation

import androidx.activity.ComponentActivity
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.test.ext.junit.runners.AndroidJUnit4
import io.github.playertwo1.promptlens.PromptLensApp
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.ui.navigation.LensApp
import io.github.playertwo1.promptlens.ui.theme.PromptLensTheme
import io.github.playertwo1.promptlens.ui.theme.ThemeMode
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class PendingRouteNavigationTest {

    @get:Rule
    val rule = createAndroidComposeRule<ComponentActivity>()

    private val graph get() = (rule.activity.application as PromptLensApp).graph

    @Test
    fun pendingModesRouteOpensModesScreenDirectly() {
        var pendingRoute by mutableStateOf<String?>(LensRoutes.MODES)
        var consumed = false

        rule.setContent {
            PromptLensTheme(mode = ThemeMode.Light) {
                LensApp(
                    graph = graph,
                    pendingRoute = pendingRoute,
                    onRouteConsumed = {
                        consumed = true
                        pendingRoute = null
                    },
                )
            }
        }

        rule.waitUntil(timeoutMillis = 5_000) { consumed }
        assertTrue(consumed)
        rule.onNodeWithText(rule.activity.getString(R.string.modes_title)).assertIsDisplayed()
    }

    @Test
    fun pendingContasRouteOpensAccountsScreenDirectly() {
        var pendingRoute by mutableStateOf<String?>(LensRoutes.CONTAS)
        var consumed = false

        rule.setContent {
            PromptLensTheme(mode = ThemeMode.Light) {
                LensApp(
                    graph = graph,
                    pendingRoute = pendingRoute,
                    onRouteConsumed = {
                        consumed = true
                        pendingRoute = null
                    },
                )
            }
        }

        rule.waitUntil(timeoutMillis = 5_000) { consumed }
        assertTrue(consumed)
        rule.onNodeWithText(rule.activity.getString(R.string.contas_title)).assertIsDisplayed()
    }
}
