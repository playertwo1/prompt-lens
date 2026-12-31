package io.github.playertwo1.promptlens.agent

import android.app.ActivityManager
import android.content.Context
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import io.github.playertwo1.promptlens.MainActivity
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/** Verdadeiro se o serviço de geração está em primeiro plano (a lista traz só os serviços do próprio app). */
@Suppress("DEPRECATION")
fun workServiceRunning(): Boolean = InstrumentationRegistry.getInstrumentation().targetContext
    .getSystemService(Context.ACTIVITY_SERVICE)
    .let { it as ActivityManager }
    .getRunningServices(Int.MAX_VALUE)
    .any { it.service.className == WorkKeepAliveService::class.java.name && it.foreground }

/** Início e parada do serviço de geração, inclusive imediatos. Uma falha de startForeground aparece depois de até 5 s. */
@RunWith(AndroidJUnit4::class)
class WorkKeepAliveServiceTest {

    @get:Rule
    val rule = createAndroidComposeRule<MainActivity>()

    private val context get() = InstrumentationRegistry.getInstrumentation().targetContext

    @Test
    fun startAndStopRepeatedlyLeavesNoServiceAndDoesNotCrash() {
        repeat(10) {
            WorkKeepAliveService.start(context)
            WorkKeepAliveService.stop(context)
        }
        Thread.sleep(7_000)
        assertFalse(workServiceRunning())

        WorkKeepAliveService.start(context)
        rule.waitUntil(10_000) { workServiceRunning() }
        WorkKeepAliveService.stop(context)
        WorkKeepAliveService.start(context)
        Thread.sleep(2_000)
        assertTrue("o último pedido foi ligar", workServiceRunning())
        WorkKeepAliveService.stop(context)
        rule.waitUntil(10_000) { !workServiceRunning() }
    }
}
