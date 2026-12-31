package io.github.playertwo1.promptlens.agent

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import androidx.annotation.RequiresApi
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import io.github.playertwo1.promptlens.MainActivity
import io.github.playertwo1.promptlens.R

/**
 * Mantém o processo ativo enquanto há uma chamada a modelo (foregroundServiceType dataSync). Notificação
 * genérica: não mostra pedido, conta nem modelo. Não guarda nem cancela a operação.
 *
 * Mesma ordem do [LoginKeepAliveService]: START por startForegroundService, STOP por startService.
 */
class WorkKeepAliveService : Service() {
    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        instance = this
    }

    override fun onDestroy() {
        if (instance === this) instance = null
        super.onDestroy()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ACTION_STOP) {
            // stopSelf(startId) só para se nenhum START mais novo chegou depois deste STOP.
            stopSelf(startId)
            return START_NOT_STICKY
        }
        val type = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC else 0
        try {
            ServiceCompat.startForeground(this, NOTIFICATION_ID, runningNotification(this), type)
        } catch (ignored: IllegalStateException) {
            // Limite diário do dataSync esgotado ou início recusado: a operação segue sem o serviço.
            startRequested = false
        }
        // Parada pedida antes deste START chegar (ou STOP recusado): não fica preso.
        if (!startRequested) stopSelf(startId)
        return START_NOT_STICKY
    }

    /** Limite de 6 h por dia do dataSync (Android 15+): o serviço sai; a operação não é cancelada. */
    @RequiresApi(Build.VERSION_CODES.VANILLA_ICE_CREAM)
    override fun onTimeout(startId: Int, fgsType: Int) {
        startRequested = false
        stopSelf()
    }

    companion object {
        internal const val NOTIFICATION_ID = 4201
        private const val CHANNEL_ID = "promptlens.work"
        private const val ACTION_START = "io.github.playertwo1.promptlens.work.START"
        private const val ACTION_STOP = "io.github.playertwo1.promptlens.work.STOP"

        @Volatile
        private var startRequested = false

        @Volatile
        private var instance: WorkKeepAliveService? = null

        fun start(context: Context) {
            ensureChannel(context)
            startRequested = true
            try {
                ContextCompat.startForegroundService(context, intent(context, ACTION_START))
            } catch (ignored: IllegalStateException) {
                // Sem tela visível o sistema pode recusar (ForegroundServiceStartNotAllowedException).
                startRequested = false
            }
        }

        fun stop(context: Context) {
            if (!startRequested) return
            startRequested = false
            try {
                context.startService(intent(context, ACTION_STOP))
            } catch (ignored: IllegalStateException) {
                // Comando recusado: encerra direto. Se o START ainda não chegou, ele mesmo se encerra.
                instance?.stopSelf()
            }
        }

        private fun intent(context: Context, action: String) = Intent(context, WorkKeepAliveService::class.java).setAction(action)

        private fun runningNotification(context: Context): Notification {
            val open = PendingIntent.getActivity(
                context,
                0,
                Intent(context, MainActivity::class.java).setFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )
            return NotificationCompat.Builder(context, CHANNEL_ID)
                .setSmallIcon(R.drawable.ic_stat_lens)
                .setContentTitle(context.getString(R.string.work_title))
                .setContentText(context.getString(R.string.work_running_body))
                .setContentIntent(open)
                .setPriority(NotificationCompat.PRIORITY_LOW)
                .setOngoing(true)
                .build()
        }

        private fun ensureChannel(context: Context) {
            val manager = context.getSystemService(NotificationManager::class.java) ?: return
            if (manager.getNotificationChannel(CHANNEL_ID) == null) {
                manager.createNotificationChannel(
                    NotificationChannel(CHANNEL_ID, context.getString(R.string.work_channel_name), NotificationManager.IMPORTANCE_LOW),
                )
            }
        }
    }
}

/** [WorkKeepAlive] de produção. */
fun workKeepAliveService(context: Context): WorkKeepAlive = object : WorkKeepAlive {
    override fun start() = WorkKeepAliveService.start(context)
    override fun stop() = WorkKeepAliveService.stop(context)
}
