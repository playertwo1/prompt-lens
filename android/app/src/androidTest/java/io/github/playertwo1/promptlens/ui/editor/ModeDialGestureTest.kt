package io.github.playertwo1.promptlens.ui.editor

import androidx.activity.ComponentActivity
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.test.TouchInjectionScope
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.dp
import androidx.test.ext.junit.runners.AndroidJUnit4
import io.github.playertwo1.promptlens.ui.theme.PromptLensTheme
import io.github.playertwo1.promptlens.ui.theme.ThemeMode
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import kotlin.math.cos
import kotlin.math.sin

private val LABELS = listOf("Auto", "Bug fix", "Spec", "Refactor")
private const val LONG_DESCRIPTION =
    "Uma descrição comprida o bastante para ocupar com certeza duas ou mais linhas em qualquer celular em retrato"
private val DESCRIPTIONS = listOf("Curta", LONG_DESCRIPTION, "Outra curta", "Mais uma")

/** Disputa entre o anel e a rolagem da tela. Os arrastos são em fração do raio, a partir do centro do anel. */
@RunWith(AndroidJUnit4::class)
class ModeDialGestureTest {

    @get:Rule
    val rule = createAndroidComposeRule<ComponentActivity>()

    private val scroll = ScrollState(0)
    private var selected by mutableIntStateOf(0)
    private var actions = 0

    private fun show() {
        rule.setContent {
            PromptLensTheme(mode = ThemeMode.System) {
                Column(Modifier.fillMaxSize().verticalScroll(scroll)) {
                    Spacer(Modifier.height(40.dp))
                    ModeDial(
                        labels = LABELS,
                        descriptions = DESCRIPTIONS,
                        selectedIndex = selected,
                        onSelect = { selected = it },
                        actionLabel = "Melhorar",
                        onAction = { actions++ },
                    )
                    Spacer(Modifier.height(1000.dp))
                }
            }
        }
    }

    private fun touch(block: TouchInjectionScope.() -> Unit) {
        rule.onNodeWithTag("mode_dial").performTouchInput(block)
        rule.waitForIdle()
    }

    /** Ponto a [radius] raios do centro; [degrees] cresce no sentido horário e -90 é o topo. */
    private fun TouchInjectionScope.at(degrees: Float, radius: Float = 0.85f): Offset {
        val radians = Math.toRadians(degrees.toDouble())
        return center + Offset(cos(radians).toFloat(), sin(radians).toFloat()) * (width / 2f * radius)
    }

    /** Um dedo passando pelos [points], em passos menores que o slop, como num aparelho. */
    private fun TouchInjectionScope.trace(points: List<Offset>) {
        down(points.first())
        for (index in 1 until points.size) {
            val from = points[index - 1]
            val step = (points[index] - from) / 40f
            repeat(40) { moveTo(from + step * (it + 1f)) }
        }
        up()
    }

    private fun assertDragStaysOnTheRing(start: Float, delta: TouchInjectionScope.() -> Offset) {
        show()
        touch {
            val from = at(start)
            trace(listOf(from, from + delta()))
        }
        assertEquals(0, scroll.value)
    }

    @Test
    fun verticalDragAtTheTopDoesNotScroll() = assertDragStaysOnTheRing(-90f) { Offset(0f, -150.dp.toPx()) }

    @Test
    fun verticalDragAtTheBottomDoesNotScroll() = assertDragStaysOnTheRing(90f) { Offset(0f, -150.dp.toPx()) }

    @Test
    fun sixtyDegreeDragDoesNotScroll() = assertDragStaysOnTheRing(-90f) {
        Offset(75.dp.toPx(), -130.dp.toPx())
    }

    @Test
    fun radialThenTangentialDragDoesNotScroll() {
        show()
        touch {
            val from = at(-90f)
            val bend = from + Offset(0f, -40.dp.toPx())
            trace(listOf(from, bend, bend + Offset(120.dp.toPx(), 0f)))
        }
        assertEquals(0, scroll.value)
    }

    @Test
    fun dialStaysStillInEveryMode() {
        show()
        fun top() = rule.onNodeWithTag("mode_dial").getUnclippedBoundsInRoot().top.value
        val first = top()
        LABELS.indices.forEach { index ->
            selected = index
            rule.waitForIdle()
            assertEquals(LABELS[index], first, top(), 0.5f)
        }
    }

    @Test
    fun hiddenDescriptionsStayOutOfTheAccessibilityTree() {
        show()
        rule.onAllNodesWithText("Curta").assertCountEquals(1)
        rule.onAllNodesWithText(LONG_DESCRIPTION).assertCountEquals(0)
    }

    @Test
    fun dragOutsideTheRingScrollsTheScreen() {
        show()
        touch {
            val corner = Offset(4f, height - 4f)
            trace(listOf(corner, corner + Offset(0f, -150.dp.toPx())))
        }
        assertTrue(scroll.value > 0)
        assertEquals(0, selected)
    }

    @Test
    fun tangentialDragTurnsTheRing() {
        show()
        touch { trace(List(12) { at(-90f + it * 5f) }) }
        assertEquals(3, selected)
        assertEquals(0, scroll.value)
    }

    @Test
    fun tappingANameSelectsIt() {
        show()
        touch {
            down(at(-45f, radius = 140f / 168f))
            up()
        }
        assertEquals(1, selected)
    }

    @Test
    fun centerButtonStillFires() {
        show()
        touch {
            down(center)
            up()
        }
        assertEquals(1, actions)
    }
}
