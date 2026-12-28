package io.github.playertwo1.promptlens.agent

import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import io.github.playertwo1.promptlens.MainActivity
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Início e parada imediatos do serviço de login: dez vezes, sem crash. O MainActivity fica em primeiro plano,
 * então o processo pode iniciar um serviço de primeiro plano. Uma falha de startForeground aparece depois de
 * até 5 s, por isso a espera final.
 */
@RunWith(AndroidJUnit4::class)
class LoginKeepAliveServiceTest {

    @get:Rule
    val rule = createAndroidComposeRule<MainActivity>()

    @Test
    fun startAndStopImmediatelyTenTimesWithoutCrashing() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        repeat(10) {
            LoginKeepAliveService.start(context) { }
            LoginKeepAliveService.stop(context)
        }
        Thread.sleep(7_000)
        assertTrue("o processo deve continuar vivo depois dos ciclos", rule.activity.isFinishing.not())
    }

    @Test
    fun stopWithoutAStartDoesNothing() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        LoginKeepAliveService.stop(context)
        Thread.sleep(500)
        assertTrue(rule.activity.isFinishing.not())
    }
}
