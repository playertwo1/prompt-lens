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
 * Mantém o processo ativo só durante o login no navegador (foregroundServiceType shortService, API 34+).
 * Notificação genérica: não mostra conta, token nem conteúdo. O limite do sistema é tratado em [handleTimeout].
 *
 * Ordem: [start] envia ACTION_START por startForegroundService; [stop] envia ACTION_STOP depois disso. O
 * sistema entrega os dois na ordem, então o startForeground acontece sempre antes da parada (sem
 * ForegroundServiceDidNotStartInTime, mesmo com início e parada imediatos).
 */
class LoginKeepAliveService : Service() {
    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        // Só START exige startForeground (vindo de startForegroundService). STOP vai por startService e
        // nunca chama startForeground: sem isso, uma parada em segundo plano poderia ser recusada.
        if (intent?.action == ACTION_STOP) {
            // stopSelf(startId) só para se nenhum START mais novo chegou depois deste STOP.
            stopSelf(startId)
        } else {
            ensureForeground()
        }
        return START_NOT_STICKY
    }

    private fun ensureForeground() {
        val type = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            ServiceInfo.FOREGROUND_SERVICE_TYPE_SHORT_SERVICE
        } else {
            0
        }
        ServiceCompat.startForeground(this, NOTIFICATION_ID, waitingNotification(this), type)
    }

    /** Chamado pelo sistema na API 34 (sem tipo) e na 35+ (com tipo). As duas levam ao mesmo método. */
    @RequiresApi(Build.VERSION_CODES.UPSIDE_DOWN_CAKE)
    override fun onTimeout(startId: Int) {
        handleTimeout()
    }

    @RequiresApi(Build.VERSION_CODES.VANILLA_ICE_CREAM)
    override fun onTimeout(startId: Int, fgsType: Int) {
        handleTimeout()
    }

    /**
     * Idempotente: a segunda chamada (ou a da outra sobrecarga) não faz nada. Limpa também o pedido de
     * parada, então um [stop] depois do limite do sistema não envia nada (não há startService em segundo plano).
     */
    private fun handleTimeout() {
        val handler = takeTimeoutHandler()
        handler?.invoke()
        stopSelf()
    }

    companion object {
        private const val NOTIFICATION_ID = 4101
        private const val CHANNEL_ID = "promptlens.login"
        private const val ACTION_START = "io.github.playertwo1.promptlens.login.START"
        private const val ACTION_STOP = "io.github.playertwo1.promptlens.login.STOP"

        private val lock = Any()
        private var timeoutHandler: (() -> Unit)? = null
        private var startRequested = false

        private fun takeTimeoutHandler(): (() -> Unit)? = synchronized(lock) {
            val handler = timeoutHandler
            timeoutHandler = null
            startRequested = false
            handler
        }

        /** Inicia o serviço. [onTimeout] cancela o login quando o sistema encerra o serviço. */
        fun start(context: Context, onTimeout: () -> Unit) {
            synchronized(lock) {
                timeoutHandler = onTimeout
                startRequested = true
            }
            ensureChannel(context)
            val intent = Intent(context, LoginKeepAliveService::class.java).setAction(ACTION_START)
            ContextCompat.startForegroundService(context, intent)
        }

        /**
         * Encerra o serviço iniciado por [start]. Vai pelo mesmo canal de comandos (startService), para
         * chegar depois do START, nunca antes. Sem START pedido, ou depois do limite do sistema (que já
         * encerrou o serviço), não há nada a enviar. Seguro de chamar em qualquer estado: se o sistema recusar
         * o startService (app em segundo plano), o serviço já está sendo encerrado pelo próprio sistema.
         */
        fun stop(context: Context) {
            val wasStarted = synchronized(lock) {
                timeoutHandler = null
                startRequested.also { startRequested = false }
            }
            if (!wasStarted) return
            try {
                context.startService(Intent(context, LoginKeepAliveService::class.java).setAction(ACTION_STOP))
            } catch (refused: IllegalStateException) {
                // Em segundo plano o sistema recusa o comando; o limite do shortService encerra o serviço.
            }
        }

        /** Notificação de conclusão: toque leva ao app (a Activity não é trazida à frente daqui). */
        fun notifyFinished(context: Context, success: Boolean) {
            ensureChannel(context)
            val text = context.getString(if (success) R.string.login_done_body else R.string.login_failed_body)
            val notification = baseBuilder(context)
                .setContentTitle(context.getString(R.string.login_title))
                .setContentText(text)
                .setAutoCancel(true)
                .build()
            context.getSystemService(NotificationManager::class.java)?.notify(NOTIFICATION_ID + 1, notification)
        }

        private fun waitingNotification(context: Context): Notification =
            baseBuilder(context)
                .setContentTitle(context.getString(R.string.login_title))
                .setContentText(context.getString(R.string.login_waiting_body))
                .setOngoing(true)
                .build()

        private fun baseBuilder(context: Context): NotificationCompat.Builder {
            val open = PendingIntent.getActivity(
                context,
                0,
                Intent(context, MainActivity::class.java).setFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )
            return NotificationCompat.Builder(context, CHANNEL_ID)
                .setSmallIcon(R.drawable.ic_stat_lens)
                .setContentIntent(open)
                .setPriority(NotificationCompat.PRIORITY_LOW)
        }

        private fun ensureChannel(context: Context) {
            val manager = context.getSystemService(NotificationManager::class.java) ?: return
            if (manager.getNotificationChannel(CHANNEL_ID) == null) {
                manager.createNotificationChannel(
                    NotificationChannel(CHANNEL_ID, context.getString(R.string.login_channel_name), NotificationManager.IMPORTANCE_LOW),
                )
            }
        }
    }
}
