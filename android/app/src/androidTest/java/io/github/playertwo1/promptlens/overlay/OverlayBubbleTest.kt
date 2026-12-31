package io.github.playertwo1.promptlens.overlay

import android.accessibilityservice.AccessibilityServiceInfo
import android.app.Activity
import android.app.Instrumentation
import android.app.NotificationManager
import android.app.UiAutomation
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.graphics.Bitmap
import android.os.ParcelFileDescriptor
import android.view.accessibility.AccessibilityNodeInfo
import androidx.test.core.app.ActivityScenario
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import io.github.playertwo1.promptlens.MainActivity
import io.github.playertwo1.promptlens.PromptLensApp
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.TestAttachmentProvider
import io.github.playertwo1.promptlens.resetSimulatedAgentState
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File

/**
 * Balão sobre outro app, em emulador. A permissão é concedida por appops no próprio teste.
 * As janelas são lidas no dumpsys por bloco "Window #N Window{hash uX PromptLensBalao}:", exigindo
 * mHasSurface=true. Toques e teclas vão pelo shell (`input`), pois o painel não está na janela do Compose test rule.
 */
@RunWith(AndroidJUnit4::class)
class OverlayBubbleTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val uiAutomation: UiAutomation get() = sharedAutomation
    private val context: Context get() = instrumentation.targetContext
    private var scenario: ActivityScenario<MainActivity>? = null
    private val pkg: String get() = context.packageName
    private val graph get() = (context.applicationContext as PromptLensApp).graph

    @Before
    fun grantOverlayAndNotifications() {
        shell("appops set $pkg SYSTEM_ALERT_WINDOW allow")
        shell("pm grant $pkg android.permission.POST_NOTIFICATIONS")
        graph.editor.updateText("")
        graph.sessions.updateOverlayDraft("")
        // A posição da lente persiste entre testes: cada teste começa do lado padrão (direita).
        OverlayPrefs(context).saveAnchor(LensAnchor.Default)
        shell("settings put system accelerometer_rotation 0")
        shell("settings put system user_rotation 0")
    }

    /** Limpeza que nunca mascara o resultado do teste: cada passo tenta e segue. */
    @After
    fun stopAndRestore() {
        runCatching { scenario?.close() }
        scenario = null
        runCatching {
            context.startService(OverlayService.turnOffIntent(context))
            waitUntil { balaoWindows().isEmpty() && !OverlayService.isRunning.value }
        }
        runCatching { shell("settings put system user_rotation 0") }
        runCatching { shell("input keyevent KEYCODE_WAKEUP") }
        runCatching { shell("appops set $pkg SYSTEM_ALERT_WINDOW default") }
    }

    /** Abre a Activity, liga o balão enquanto ela está visível e vai para a tela inicial. */
    private fun startBubbleOverHome() {
        val launched = ActivityScenario.launch(MainActivity::class.java)
        scenario = launched
        launched.onActivity { activity -> assertTrue(OverlayService.start(activity)) }
        waitUntil { OverlayService.isRunning.value }
        // Com o app visível o balão fica oculto.
        assertEquals(0, balaoWindows().size)
        shell("input keyevent KEYCODE_HOME")
        try {
            waitUntil { balaoWindows().size == 1 }
        } catch (timeout: AssertionError) {
            throw AssertionError(
                "${timeout.message}; OverlayGate.appVisible=${OverlayGate.appVisible.value}; " +
                    "OverlayService.isRunning=${OverlayService.isRunning.value}; ${topResumedActivity()}",
                timeout,
            )
        }
        waitBubbleReady()
    }

    /** Linha `topResumedActivity` do dumpsys de atividades: qual Activity está em primeiro plano. */
    private fun topResumedActivity(): String = shell("dumpsys activity activities").lineSequence()
        .firstOrNull { it.contains("topResumedActivity") }
        ?.trim()
        ?: "topResumedActivity ausente no dumpsys"

    /**
     * A janela muda de tamanho no dumpsys antes de o Compose recompor o conteúdo (primeira composição ou
     * troca lente/painel). Um toque nesse intervalo cai no conteúdo anterior. Espera a geometria ficar igual
     * em duas leituras seguidas e mais um quadro.
     */
    private fun waitBubbleReady() {
        waitUntil {
            val first = balaoWindows()
            Thread.sleep(BUBBLE_SETTLE_MS)
            first.size == 1 && first == balaoWindows()
        }
        runCatching { uiAutomation.waitForIdle(300, 2_000) }
        Thread.sleep(BUBBLE_SETTLE_MS)
    }

    @Test
    fun hiddenWhileMainActivityVisibleAndShownOnHome() {
        startBubbleOverHome()
    }

    @Test
    fun openAndCollapseTwentyTimesLeavesOneWindowWithSameText() {
        startBubbleOverHome()
        val lens = balaoWindows().single()
        val centerX = (lens.left + lens.right) / 2
        val centerY = (lens.top + lens.bottom) / 2
        repeat(20) { round ->
            shell("input tap $centerX $centerY")
            waitUntil { balaoWindows().size == 1 && balaoWindows().single().height > lens.height }
            assertEquals("uma janela na rodada $round", 1, balaoWindows().size)
            // Voltar só chega ao painel depois que a janela recebe o foco (a troca de foco é assíncrona).
            waitUntil { balaoFocused() }
            shell("input keyevent KEYCODE_BACK")
            waitUntil { balaoWindows().single().height == lens.height }
            // A janela encolhe na hora; o conteúdo da lente recompõe no quadro seguinte. Espera antes do próximo toque.
            waitBubbleReady()
        }
        assertEquals(1, balaoWindows().size)
        assertTrue(graph.editor.snapshot().text.isEmpty())
    }

    @Test
    fun typingInPanelReachesEditorSession() {
        startBubbleOverHome()
        val lens = balaoWindows().single()
        shell("input tap ${(lens.left + lens.right) / 2} ${(lens.top + lens.bottom) / 2}")
        waitUntil { balaoWindows().singleOrNull()?.let { it.height > lens.height } == true }
        // Mede só depois que o painel para de crescer; antes disso o toque cai fora do campo.
        waitBubbleReady()
        val panel = balaoWindows().single()
        // Área de texto do campo, medida em dp a partir do topo do painel: alça, cabeçalho, chips e
        // espaçamentos (~136 dp) mais o rótulo interno do campo. Modo compacto não tem linha de modos.
        val density = context.resources.displayMetrics.density
        shell("input tap ${(panel.left + panel.right) / 2} ${panel.top + (EDITOR_TEXT_OFFSET_DP * density).toInt()}")
        // O toque abre o teclado e reinicia a conexão de entrada; o painel ainda muda de altura. Digitar antes
        // disso perde texto. Espera por condição: painel com foco, teclado visível e geometria estável.
        waitUntil { balaoFocused() && keyboardShown() }
        waitBubbleReady()
        shell("input text corrigido")
        waitUntil { graph.editor.snapshot().text.contains("corrigido") }
        assertTrue(graph.editor.snapshot().text.contains("corrigido"))
    }

    @Test
    fun revokingPermissionDuringUseRemovesWindowWithoutCrash() {
        startBubbleOverHome()
        shell("appops set $pkg SYSTEM_ALERT_WINDOW ignore")
        waitUntil { balaoWindows().isEmpty() && !OverlayService.isRunning.value }
        // Chegar aqui prova que o processo não caiu.
        assertFalse(OverlayService.isRunning.value)
    }

    @Test
    fun turningOffRemovesWindowAndServiceNotification() {
        startBubbleOverHome()
        context.startService(OverlayService.turnOffIntent(context))
        waitUntil { balaoWindows().isEmpty() && !OverlayService.isRunning.value }
        assertEquals(0, balaoWindows().size)
        val manager = context.getSystemService(NotificationManager::class.java)
        assertFalse(manager.activeNotifications.any { it.id == OverlayNotifications.SERVICE_NOTIFICATION_ID })
    }

    @Test
    fun draggingLensToOtherHalfSnapsToOppositeEdge() {
        startBubbleOverHome()
        val lens = balaoWindows().single()
        val density = context.resources.displayMetrics.density
        val screenWidth = context.resources.displayMetrics.widthPixels
        val marginPx = (MARGIN_DP * density).toInt()
        assertTrue("a lente começa na metade direita", lens.left > screenWidth / 2)
        val y = (lens.top + lens.bottom) / 2
        shell("input swipe ${(lens.left + lens.right) / 2} $y ${screenWidth / 5} $y 500")
        waitUntil { balaoWindows().single().left <= marginPx + SNAP_TOLERANCE_PX }
        assertTrue(balaoWindows().single().left < screenWidth / 2)
        assertEquals(LensSide.Left, OverlayPrefs(context).readAnchor().side)
    }

    @Test
    fun turningOffFromNotificationActionRemovesWindowAndNotification() {
        startBubbleOverHome()
        val manager = context.getSystemService(NotificationManager::class.java)
        val offTitle = context.getString(R.string.overlay_action_off)
        val notification = waitValue {
            manager.activeNotifications.firstOrNull { it.id == OverlayNotifications.SERVICE_NOTIFICATION_ID }?.notification
        }
        val action = notification.actions.first { it.title == offTitle }
        action.actionIntent.send()
        waitUntil { balaoWindows().isEmpty() && !OverlayService.isRunning.value }
        waitUntil { manager.activeNotifications.none { it.id == OverlayNotifications.SERVICE_NOTIFICATION_ID } }
        assertEquals(0, balaoWindows().size)
    }

    @Test
    fun togglingAppVisibilityThirtyTimesKeepsSingleWindow() {
        startBubbleOverHome()
        repeat(30) {
            OverlayGate.setAppVisible(true)
            Thread.sleep(10)
            OverlayGate.setAppVisible(false)
            Thread.sleep(10)
        }
        waitUntil { balaoWindows().size == 1 }
        Thread.sleep(500)
        assertEquals(1, balaoWindows().size)
        assertTrue(OverlayService.isRunning.value)
    }

    @Test
    fun rotationKeepsSingleWindowInsideScreen() {
        startBubbleOverHome()
        shell("settings put system user_rotation 1")
        waitUntil { balaoWindows().size == 1 }
        val window = balaoWindows().single()
        val screenSide = maxOf(context.resources.displayMetrics.widthPixels, context.resources.displayMetrics.heightPixels)
        assertTrue(window.left >= 0 && window.right <= screenSide)
        assertTrue(window.top >= 0 && window.bottom <= screenSide)
        assertEquals(1, balaoWindows().size)
    }

    @Test
    fun screenOffCollapsesOpenPanel() {
        startBubbleOverHome()
        val lens = balaoWindows().single()
        shell("input tap ${(lens.left + lens.right) / 2} ${(lens.top + lens.bottom) / 2}")
        waitUntil { balaoWindows().single().height > lens.height }
        shell("input keyevent KEYCODE_SLEEP")
        waitUntil { balaoWindows().singleOrNull()?.height == lens.height }
        shell("input keyevent KEYCODE_WAKEUP")
        assertEquals(1, balaoWindows().size)
    }

    @Test
    fun hidingOverlayPreservesDraftAndRestoresLiveUpdates() {
        startBubbleOverHome()
        val lens = balaoWindows().single()
        shell("input tap ${(lens.left + lens.right) / 2} ${(lens.top + lens.bottom) / 2}")
        waitUntil { balaoWindows().size == 1 && balaoWindows().single().height > lens.height }
        waitBubbleReady()

        graph.editor.updateText("rascunho antes de ocultar")
        waitValue { findNodeBounds(textOrDesc = "rascunho antes de ocultar") }

        OverlayGate.setAppVisible(true)
        waitUntil { balaoWindows().isEmpty() }

        graph.editor.updateText("rascunho atualizado oculto")
        OverlayGate.setAppVisible(false)
        waitUntil { balaoWindows().size == 1 }
        waitBubbleReady()

        val restoredLens = balaoWindows().single()
        shell("input tap ${(restoredLens.left + restoredLens.right) / 2} ${(restoredLens.top + restoredLens.bottom) / 2}")
        waitUntil { balaoWindows().size == 1 && balaoWindows().single().height > restoredLens.height }
        waitBubbleReady()

        waitValue { findNodeBounds(textOrDesc = "rascunho atualizado oculto") }
        graph.editor.updateText("rascunho ao vivo")
        waitValue { findNodeBounds(textOrDesc = "rascunho ao vivo") }
        assertEquals("rascunho ao vivo", graph.editor.snapshot().text)
    }

    @Test
    fun screenOffAndOnPreservesDraftAndRestoresLiveUpdates() {
        startBubbleOverHome()
        val lens = balaoWindows().single()
        shell("input tap ${(lens.left + lens.right) / 2} ${(lens.top + lens.bottom) / 2}")
        waitUntil { balaoWindows().size == 1 && balaoWindows().single().height > lens.height }
        waitBubbleReady()

        graph.editor.updateText("rascunho antes da tela apagar")
        waitValue { findNodeBounds(textOrDesc = "rascunho antes da tela apagar") }

        shell("input keyevent KEYCODE_SLEEP")
        waitUntil { balaoWindows().singleOrNull()?.height == lens.height }

        graph.editor.updateText("rascunho com tela apagada")
        shell("input keyevent KEYCODE_WAKEUP")
        waitUntil { balaoWindows().size == 1 }
        waitBubbleReady()

        val wokenLens = balaoWindows().single()
        shell("input tap ${(wokenLens.left + wokenLens.right) / 2} ${(wokenLens.top + wokenLens.bottom) / 2}")
        waitUntil { balaoWindows().size == 1 && balaoWindows().single().height > wokenLens.height }
        waitBubbleReady()

        waitValue { findNodeBounds(textOrDesc = "rascunho com tela apagada") }
        graph.editor.updateText("rascunho apos acordar")
        waitValue { findNodeBounds(textOrDesc = "rascunho apos acordar") }
        assertEquals("rascunho apos acordar", graph.editor.snapshot().text)
    }

    @Test
    fun attachFromRealBubbleHidesOverlayDuringPickerAndRestoresPanelWithoutMainActivity() {
        TestAttachmentProvider.clear()
        resetSimulatedAgentState()
        startBubbleOverHome()
        val lens = balaoWindows().single()
        shell("input tap ${(lens.left + lens.right) / 2} ${(lens.top + lens.bottom) / 2}")
        waitUntil { balaoWindows().size == 1 && balaoWindows().single().height > lens.height && balaoFocused() }
        waitBubbleReady()

        val agentTab = waitValue { findNodeBounds(textOrDesc = context.getString(R.string.overlay_tab_agent)) }
        shell("input tap ${agentTab.centerX()} ${agentTab.centerY()}")
        waitBubbleReady()
        val inputBounds = waitAgentField()
        shell("input tap ${inputBounds.centerX()} ${inputBounds.centerY()}")
        waitUntil { keyboardShown() }
        shell("input text rascunho")
        waitValue { findNodeBounds(textOrDesc = "rascunho") }
        shell("input keyevent KEYCODE_BACK")
        waitUntil { !keyboardShown() }
        waitBubbleReady()

        // 1. Cancelar no seletor real sem conversa prévia não deixa conversa vazia.
        val cancelMonitor = instrumentation.addMonitor(
            openDocumentFilter(),
            Instrumentation.ActivityResult(Activity.RESULT_CANCELED, null),
            true,
        )
        try {
            val attachBounds = waitValue { findNodeBounds(textOrDesc = context.getString(R.string.conversa_attach_cd)) }
            shell("input tap ${attachBounds.centerX()} ${attachBounds.centerY()}")
            waitUntil { cancelMonitor.hits == 1 }
        } finally {
            instrumentation.removeMonitor(cancelMonitor)
        }
        waitUntil { balaoWindows().size == 1 && balaoWindows().single().height > lens.height }
        assertTrue(graph.sessions.sessions.value.isEmpty())
        assertTrue(!topResumedActivity().contains("MainActivity"))

        // 2. Anexar pelo seletor real restaura o painel expandido com chip e rascunho, sem MainActivity.
        val uri = TestAttachmentProvider.put("real-bubble", "balao_real.txt", "conteudo_real_balao")
        val okMonitor = instrumentation.addMonitor(
            openDocumentFilter(),
            Instrumentation.ActivityResult(Activity.RESULT_OK, Intent().setData(uri)),
            true,
        )
        try {
            val attachAgain = waitValue { findNodeBounds(textOrDesc = context.getString(R.string.conversa_attach_cd)) }
            shell("input tap ${attachAgain.centerX()} ${attachAgain.centerY()}")
            waitUntil { okMonitor.hits == 1 }
        } finally {
            instrumentation.removeMonitor(okMonitor)
        }
        waitUntil(timeoutMs = 8_000) {
            balaoWindows().size == 1 &&
                balaoWindows().single().height > lens.height &&
                graph.sessions.sessions.value.firstOrNull()?.draftAttachments?.any { it.name == "balao_real.txt" } == true
        }
        waitValue { findNodeBounds(textOrDesc = "balao_real.txt") }
        waitUntil {
            uiAutomation.windows.any { win ->
                val root = win.root ?: return@any false
                findNode(root) { n -> n.isEditable && n.text?.toString()?.contains("rascunho") == true } != null
            }
        }
        assertTrue(!topResumedActivity().contains("MainActivity"))
        TestAttachmentProvider.clear()
    }

    @Test
    fun rotationWhileOverlayPickerIsOpenHidesAndRestoresBubble() {
        resetSimulatedAgentState()
        val sessionId = runBlocking { graph.agents.newConversation() }!!
        startBubbleOverHome()
        waitBubbleReady()
        val lens = balaoWindows().single()
        shell("input tap ${(lens.left + lens.right) / 2} ${(lens.top + lens.bottom) / 2}")
        waitUntil(timeoutMs = 8_000) { balaoWindows().size == 1 && balaoWindows().single().height > lens.height }

        val pickerMonitor = instrumentation.addMonitor(
            openDocumentFilter(),
            null,
            false,
        )
        val pickerScenario = ActivityScenario.launch<OverlayDocumentPickerActivity>(
            OverlayDocumentPickerActivity.intent(context, sessionId, 0L),
        )
        try {
            waitUntil { OverlayGate.pickerVisible.value && balaoWindows().isEmpty() }
            shell("settings put system user_rotation 1")
            waitUntil(timeoutMs = 5_000) {
                context.resources.configuration.orientation == android.content.res.Configuration.ORIENTATION_LANDSCAPE
            }
            assertTrue(OverlayGate.pickerVisible.value)
            assertEquals(0, balaoWindows().size)
        } finally {
            shell("settings put system user_rotation 0")
            instrumentation.removeMonitor(pickerMonitor)
            pickerScenario.close()
        }
        waitUntil(timeoutMs = 8_000) {
            !OverlayGate.pickerVisible.value &&
                balaoWindows().size == 1 &&
                balaoWindows().single().height > lens.height
        }
    }

    @Test
    fun leavingRealDocumentPickerViaHomeRestoresBubbleAndCancelsEmptySession() {
        TestAttachmentProvider.clear()
        resetSimulatedAgentState()
        startBubbleOverHome()
        val lens = balaoWindows().single()
        shell("input tap ${(lens.left + lens.right) / 2} ${(lens.top + lens.bottom) / 2}")
        waitUntil { balaoWindows().size == 1 && balaoWindows().single().height > lens.height && balaoFocused() }
        waitBubbleReady()

        val agentTab = waitValue { findNodeBounds(textOrDesc = context.getString(R.string.overlay_tab_agent)) }
        shell("input tap ${agentTab.centerX()} ${agentTab.centerY()}")
        waitBubbleReady()
        val inputBounds = waitAgentField()
        shell("input tap ${inputBounds.centerX()} ${inputBounds.centerY()}")
        waitUntil { keyboardShown() }
        shell("input text rascunho_home")
        waitValue { findNodeBounds(textOrDesc = "rascunho_home") }
        shell("input keyevent KEYCODE_BACK")
        waitUntil { !keyboardShown() }
        waitBubbleReady()

        val attachBounds = waitValue { findNodeBounds(textOrDesc = context.getString(R.string.conversa_attach_cd)) }
        shell("input tap ${attachBounds.centerX()} ${attachBounds.centerY()}")
        waitUntil(timeoutMs = 8_000) {
            OverlayGate.pickerVisible.value &&
                balaoWindows().isEmpty() &&
                topResumedActivity().lowercase().contains("documentsui")
        }
        val am = context.getSystemService(android.app.ActivityManager::class.java)
        waitUntil(timeoutMs = 5_000) {
            am.appTasks.any { t ->
                val info = t.taskInfo ?: return@any false
                info.baseIntent.component?.className == OverlayDocumentPickerActivity::class.java.name && info.isVisible
            }
        }
        val openTasks = am.appTasks.map { t ->
            val info = t.taskInfo ?: return@map "null"
            "id=${info.taskId},vis=${info.isVisible},run=${info.isRunning},num=${info.numActivities},top=${info.topActivity?.className},base=${info.baseIntent.component?.className}"
        }
        val openImp = am.runningAppProcesses?.firstOrNull { it.processName == pkg }?.importance
        android.util.Log.i("PromptLensProbe", "WHILE_PICKER_OPEN tasks=$openTasks importance=$openImp")
        assertEquals(1, graph.sessions.sessions.value.size)

        shell("input keyevent KEYCODE_HOME")
        Thread.sleep(1000)
        val homeTasks = am.appTasks.map { t ->
            val info = t.taskInfo ?: return@map "null"
            "id=${info.taskId},vis=${info.isVisible},run=${info.isRunning},num=${info.numActivities},top=${info.topActivity?.className},base=${info.baseIntent.component?.className}"
        }
        val homeImp = am.runningAppProcesses?.firstOrNull { it.processName == pkg }?.importance
        android.util.Log.i("PromptLensProbe", "AFTER_HOME tasks=$homeTasks importance=$homeImp")

        try {
            waitUntil(timeoutMs = 6_000) {
                !OverlayGate.pickerVisible.value &&
                    balaoWindows().size == 1 &&
                    balaoWindows().single().height > lens.height
            }
        } catch (timeout: AssertionError) {
            throw AssertionError(
                "${timeout.message}; pickerVisible=${OverlayGate.pickerVisible.value}; " +
                    "openTasks=$openTasks openImp=$openImp; homeTasks=$homeTasks homeImp=$homeImp",
                timeout,
            )
        }
        assertTrue(graph.sessions.sessions.value.isEmpty())
        assertEquals("rascunho_home", graph.sessions.overlayDraft.value)
    }

    // ---- utilitários ----------------------------------------------------------------------

    private fun balaoAccessibilityRoot(): AccessibilityNodeInfo? = uiAutomation.windows.firstNotNullOfOrNull { win ->
        win.root?.takeIf { it.packageName?.toString() == pkg }
    }

    private fun findNodeBounds(textOrDesc: String): android.graphics.Rect? {
        val root = balaoAccessibilityRoot() ?: return null
        val node = findNode(root) { n ->
            n.text?.toString()?.contains(textOrDesc) == true ||
                n.contentDescription?.toString()?.contains(textOrDesc) == true
        } ?: return null
        return android.graphics.Rect().also { node.getBoundsInScreen(it) }
    }

    /**
     * Campo da aba Agente. A árvore de acessibilidade ainda mostra a aba anterior por um instante, com o
     * campo dela em outra posição: espera um item que só existe na aba Agente e duas leituras iguais.
     */
    private fun waitAgentField(): android.graphics.Rect {
        waitValue { findNodeBounds(textOrDesc = context.getString(R.string.conversa_attach_cd)) }
        return waitValue {
            val first = findEditableBounds()
            Thread.sleep(BUBBLE_SETTLE_MS)
            first?.takeIf { it == findEditableBounds() }
        }
    }

    private fun findEditableBounds(): android.graphics.Rect? {
        val root = balaoAccessibilityRoot() ?: return null
        val node = findNode(root) { it.isEditable } ?: return null
        return android.graphics.Rect().also { node.getBoundsInScreen(it) }
    }

    private fun findNode(root: AccessibilityNodeInfo, predicate: (AccessibilityNodeInfo) -> Boolean): AccessibilityNodeInfo? {
        if (predicate(root)) return root
        for (i in 0 until root.childCount) {
            val child = root.getChild(i) ?: continue
            val found = findNode(child, predicate)
            if (found != null) return found
        }
        return null
    }

    private fun openDocumentFilter(): IntentFilter = IntentFilter(Intent.ACTION_OPEN_DOCUMENT).apply {
        addCategory(Intent.CATEGORY_OPENABLE)
        addDataType("*/*")
    }

    /** Verdadeiro quando a janela do balão é a janela com foco (`mCurrentFocus`) no dumpsys. */
    private fun balaoFocused(): Boolean = shell("dumpsys window").lineSequence().any { line ->
        line.contains("mCurrentFocus=Window{") && line.contains(" ${OverlayWindowController.WINDOW_TITLE}}")
    }

    /** Teclado visível segundo o serviço de métodos de entrada (`mInputShown=true`, confirmado na API 36). */
    private fun keyboardShown(): Boolean = shell("dumpsys input_method").contains("mInputShown=true")

    private fun shell(command: String): String = ParcelFileDescriptor.AutoCloseInputStream(uiAutomation.executeShellCommand(command))
        .bufferedReader().use { it.readText() }

    /**
     * Retângulos das janelas do balão. Cada bloco do dumpsys começa em
     * `Window #N Window{<hash> uX PromptLensBalao}:` e termina no próximo `Window #`. Conta só o bloco
     * que tem `mHasSurface=true` e usa o último `frame=[l,t][r,b]` dele (a linha "Frames:" traz parent,
     * display e frame; só `frame=` é a posição da janela).
     */
    private fun balaoWindows(): List<Rect> = parseBalaoWindows(shell("dumpsys window windows"))

    private fun <T : Any> waitValue(timeoutMs: Long = 5_000, supplier: () -> T?): T {
        val deadline = System.currentTimeMillis() + timeoutMs
        while (System.currentTimeMillis() < deadline) {
            supplier()?.let { return it }
            Thread.sleep(150)
        }
        // Imagem da tela no momento da falha, em Android/data/<pacote>/files/qa.
        runCatching {
            val out = File(context.getExternalFilesDir(null), "qa").apply { mkdirs() }
            File(out, "balao-falha.png").outputStream().use {
                uiAutomation.takeScreenshot().compress(Bitmap.CompressFormat.PNG, 100, it)
            }
        }
        throw AssertionError("Condição não atingida em $timeoutMs ms; janelas do balão agora: ${balaoWindows()}")
    }

    private fun waitUntil(timeoutMs: Long = 5_000, condition: () -> Boolean) {
        waitValue(timeoutMs) { if (condition()) Unit else null }
    }

    private data class Rect(val left: Int, val top: Int, val right: Int, val bottom: Int) {
        val width: Int get() = right - left
        val height: Int get() = bottom - top
    }

    private companion object {
        /** Uma única conexão de UiAutomation por processo: cada teste cria uma instância nova do JUnit. */
        val sharedAutomation: UiAutomation by lazy {
            InstrumentationRegistry.getInstrumentation().uiAutomation.apply {
                serviceInfo = serviceInfo?.apply {
                    flags = flags or AccessibilityServiceInfo.FLAG_RETRIEVE_INTERACTIVE_WINDOWS
                }
            }
        }

        const val MARGIN_DP = 12
        const val EDITOR_TEXT_OFFSET_DP = 180
        const val BUBBLE_SETTLE_MS = 300L

        /** Tolerância para o encaixe depois da animação de 180 ms. */
        const val SNAP_TOLERANCE_PX = 4

        val WINDOW_HEADER = Regex("""^\s*Window #\d+ """)
        val BALAO_HEADER = Regex(
            """^\s*Window #\d+ Window\{[0-9a-f]+ u\d+ ${Regex.escape(OverlayWindowController.WINDOW_TITLE)}\}:""",
        )
        val HAS_SURFACE = Regex("""\bmHasSurface=true\b""")
        val FRAME = Regex("""\bframe=\[(-?\d+),(-?\d+)\]\[(-?\d+),(-?\d+)\]""")

        fun parseBalaoWindows(dump: String): List<Rect> {
            val found = mutableListOf<Rect>()
            var inBalao = false
            var hasSurface = false
            var frame: Rect? = null
            fun flush() {
                val current = frame
                if (inBalao && hasSurface && current != null) found += current
            }
            for (line in dump.lineSequence()) {
                if (BALAO_HEADER.containsMatchIn(line)) {
                    flush()
                    inBalao = true
                    hasSurface = false
                    frame = null
                    continue
                }
                if (WINDOW_HEADER.containsMatchIn(line)) {
                    flush()
                    inBalao = false
                    continue
                }
                if (!inBalao) continue
                if (HAS_SURFACE.containsMatchIn(line)) hasSurface = true
                FRAME.find(line)?.let { m ->
                    val (l, t, r, b) = m.destructured
                    frame = Rect(l.toInt(), t.toInt(), r.toInt(), b.toInt())
                }
            }
            flush()
            return found
        }
    }
}
