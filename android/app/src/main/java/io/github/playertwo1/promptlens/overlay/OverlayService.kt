package io.github.playertwo1.promptlens.overlay

import android.Manifest
import android.app.Activity
import android.app.AppOpsManager
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.Intent.ACTION_SCREEN_OFF
import android.content.Intent.ACTION_SCREEN_ON
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.content.res.Configuration
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.util.Log
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.playertwo1.promptlens.MainActivity
import io.github.playertwo1.promptlens.PromptLensApp
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.editor.ImproveState
import io.github.playertwo1.promptlens.navigation.LensDestination
import io.github.playertwo1.promptlens.navigation.LensRoutes
import io.github.playertwo1.promptlens.ui.overlay.OverlayScreen
import io.github.playertwo1.promptlens.ui.skills.LocalSkillHost
import io.github.playertwo1.promptlens.ui.skills.SkillHost
import io.github.playertwo1.promptlens.ui.theme.PromptLensTheme
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch

/**
 * Serviço em primeiro plano do balão (specialUse). Só é iniciado por [start], a partir de uma
 * Activity visível e com permissão de sobreposição. Não reinicia no boot e não é exportado.
 */
class OverlayService : Service() {
    private val graph get() = (application as PromptLensApp).graph
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private lateinit var controller: OverlayWindowController
    private var lastActivity = OverlayActivity.Idle
    private var promoted = false
    private var screenReceiverRegistered = false
    private var opWatching = false
    private var destroyed = false
    private val mainHandler = Handler(Looper.getMainLooper())

    private val appOps by lazy { getSystemService(AppOpsManager::class.java) }

    /**
     * Revogação da permissão em uso: remove a janela e para o serviço sem crash. O sistema chama este
     * listener em thread de binder; a mudança na janela só acontece na main thread, e nunca depois de onDestroy.
     */
    private val opListener = AppOpsManager.OnOpChangedListener { op, pkg ->
        if (op == AppOpsManager.OPSTR_SYSTEM_ALERT_WINDOW && pkg == packageName) {
            mainHandler.post {
                if (!destroyed && opWatching && !OverlayPermissions.canDrawOverlays(this)) stopOverlay()
            }
        }
    }

    /** Tela apagada: recolhe o painel e pausa a composição; ao acender, retoma. O balão continua ligado. */
    private val screenReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            when (intent.action) {
                ACTION_SCREEN_OFF -> {
                    controller.onCollapse()
                    controller.setScreenOff(true)
                }
                ACTION_SCREEN_ON -> controller.setScreenOff(false)
            }
        }
    }

    override fun onCreate() {
        super.onCreate()
        runningFlow.value = true
        OverlayNotifications.ensureChannel(this)
        controller = OverlayWindowController(
            appContext = applicationContext,
            prefs = OverlayPrefs(this),
            openApp = { route -> openApp(route) },
            reduceMotion = { graph.settings.reduceMotion.value },
        )
        ContextCompat.registerReceiver(
            this,
            screenReceiver,
            IntentFilter().apply {
                addAction(ACTION_SCREEN_OFF)
                addAction(ACTION_SCREEN_ON)
            },
            ContextCompat.RECEIVER_NOT_EXPORTED,
        )
        screenReceiverRegistered = true
        appOps.startWatchingMode(AppOpsManager.OPSTR_SYSTEM_ALERT_WINDOW, packageName, opListener)
        opWatching = true
        scope.launch {
            OverlayGate.appVisible.collect { visible -> controller.setHiddenByApp(visible) }
        }
        var pickerWatchJob: Job? = null
        scope.launch {
            OverlayGate.pickerVisible.collect { visible ->
                controller.setHiddenByPicker(visible)
                pickerWatchJob?.cancel()
                pickerWatchJob = if (visible) {
                    launch {
                        delay(1_000L)
                        var invisibleStreak = 0
                        // Aparelho lento: o seletor só conta como visível depois de desenhado. Antes disso,
                        // ausência não é abandono; o limite cobre quem saiu antes de ele aparecer.
                        var seen = false
                        while (OverlayGate.pickerVisible.value) {
                            val activeTaskId = OverlayGate.currentActivePicker()?.taskId
                            if (OverlayPickerCleanup.isPickerTaskVisible(this@OverlayService, activeTaskId)) {
                                seen = true
                                invisibleStreak = 0
                            } else {
                                invisibleStreak += 1
                                if (invisibleStreak >= if (seen) 2 else PICKER_OPEN_CHECKS) {
                                    OverlayPickerCleanup.abandonPicker(this@OverlayService, graph.sessions)
                                    break
                                }
                            }
                            delay(600L)
                        }
                    }
                } else {
                    null
                }
            }
        }
        scope.launch {
            graph.editor.state
                .map { it.operation.toOverlayActivity() }
                .distinctUntilChanged()
                .collect { activity ->
                    lastActivity = activity
                    if (promoted) updateNotification(activity)
                }
        }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ACTION_STOP) {
            stopOverlay()
            return START_NOT_STICKY
        }
        // Promoção imediata: startForeground antes de qualquer outra coisa.
        if (!promoteToForeground()) {
            stopSelf()
            return START_NOT_STICKY
        }
        if (!OverlayPermissions.canDrawOverlays(this)) {
            stopOverlay()
            return START_NOT_STICKY
        }
        if (OverlayGate.pickerVisible.value &&
            !OverlayPickerCleanup.isPickerTaskVisible(this, OverlayGate.currentActivePicker()?.taskId)
        ) {
            OverlayPickerCleanup.abandonPicker(this, graph.sessions)
        }
        controller.setHiddenByApp(OverlayGate.appVisible.value)
        controller.setHiddenByPicker(OverlayGate.pickerVisible.value)
        val shown = controller.show { OverlayContent() }
        if (!shown) stopOverlay()
        return START_NOT_STICKY
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        if (::controller.isInitialized) controller.onConfigurationChanged()
    }

    override fun onDestroy() {
        destroyed = true
        mainHandler.removeCallbacksAndMessages(null)
        if (screenReceiverRegistered) {
            unregisterReceiver(screenReceiver)
            screenReceiverRegistered = false
        }
        if (opWatching) {
            appOps.stopWatchingMode(opListener)
            opWatching = false
        }
        if (::controller.isInitialized) controller.destroy()
        scope.cancel()
        runningFlow.value = false
        super.onDestroy()
    }

    /**
     * Desligar: remove janela e serviço. Não cancela melhoria: se houver uma em andamento, a
     * notificação informa que ela continua no processo.
     */
    private fun stopOverlay() {
        val running = graph.editor.state.value.operation is ImproveState.Running
        promoted = false
        if (::controller.isInitialized) controller.destroy()
        stopForeground(STOP_FOREGROUND_REMOVE)
        if (running) {
            OverlayNotifications.noticeIfRunning(this, getString(R.string.overlay_off_running_notice))
        }
        stopSelf()
    }

    private fun promoteToForeground(): Boolean = try {
        val notification = OverlayNotifications.serviceNotification(this, lastActivity)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            startForeground(
                OverlayNotifications.SERVICE_NOTIFICATION_ID,
                notification,
                ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE,
            )
        } else {
            startForeground(OverlayNotifications.SERVICE_NOTIFICATION_ID, notification)
        }
        promoted = true
        true
    } catch (notAllowed: IllegalStateException) {
        // ForegroundServiceStartNotAllowedException: a janela não pode ser aberta sem primeiro plano.
        Log.w(TAG, "Serviço do balão sem primeiro plano", notAllowed)
        false
    } catch (denied: SecurityException) {
        Log.w(TAG, "Primeiro plano do balão negado", denied)
        false
    }

    private fun updateNotification(activity: OverlayActivity) {
        // Sem POST_NOTIFICATIONS a notificação do serviço não aparece; o balão segue funcionando.
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            ContextCompat.checkSelfPermission(this, Manifest.permission.POST_NOTIFICATIONS) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            return
        }
        val notification = OverlayNotifications.serviceNotification(this, activity)
        NotificationManagerCompat.from(this)
            .notify(OverlayNotifications.SERVICE_NOTIFICATION_ID, notification)
    }

    private fun openApp(route: String) {
        startActivity(
            Intent(this, MainActivity::class.java)
                .putExtra(LensDestination.EXTRA_ROUTE, route)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP),
        )
    }

    /** Conteúdo da janela: tema escolhido pelo usuário e o mesmo EditorSession do app. */
    @Composable
    private fun OverlayContent() {
        val mode by graph.settings.themeMode.collectAsStateWithLifecycle()
        val reduceMotion by graph.settings.reduceMotion.collectAsStateWithLifecycle()
        PromptLensTheme(mode = mode, reduceMotion = reduceMotion) {
            val skillHost = remember {
                SkillHost(
                    skills = graph.skills,
                    openCatalog = { controller.onOpenApp(LensRoutes.BIBLIOTECA_SKILLS) },
                    useInEditor = { text ->
                        graph.editor.replaceText(text)
                        controller.onSelectTab(OverlayTab.Improve)
                    },
                    saveToLibrary = { title, text -> graph.library.savePrompt(null, title, text) != null },
                )
            }
            CompositionLocalProvider(LocalSkillHost provides skillHost) {
                OverlayScreen(
                    controller = controller,
                    session = graph.editor,
                    agents = graph.agents,
                )
            }
        }
    }

    companion object {
        private const val TAG = "PromptLensBalao"

        /** Verificações (600 ms cada, cerca de 10 s) à espera do seletor que ainda não apareceu na tela. */
        private const val PICKER_OPEN_CHECKS = 16
        private val runningFlow = MutableStateFlow(false)

        /** Verdadeiro entre onCreate e onDestroy. A tela Balão observa para mostrar ligar ou desligar. */
        val isRunning: StateFlow<Boolean> = runningFlow.asStateFlow()

        const val ACTION_START = "io.github.playertwo1.promptlens.overlay.START"
        const val ACTION_STOP = "io.github.playertwo1.promptlens.overlay.STOP"

        /**
         * Inicia o balão. Exige Activity (usuário presente) e permissão de sobreposição. Devolve false
         * se a permissão faltar ou o sistema recusar o início em primeiro plano.
         */
        fun start(activity: Activity): Boolean {
            if (!OverlayPermissions.canDrawOverlays(activity)) return false
            return try {
                ContextCompat.startForegroundService(
                    activity,
                    Intent(activity, OverlayService::class.java).setAction(ACTION_START),
                )
                true
            } catch (notAllowed: IllegalStateException) {
                false
            } catch (denied: SecurityException) {
                false
            }
        }

        fun turnOffIntent(context: Context): Intent = Intent(context, OverlayService::class.java).setAction(ACTION_STOP)
    }
}
