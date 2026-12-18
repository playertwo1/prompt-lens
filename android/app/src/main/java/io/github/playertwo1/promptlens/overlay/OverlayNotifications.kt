package io.github.playertwo1.promptlens.overlay

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import io.github.playertwo1.promptlens.MainActivity
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.navigation.LensDestination

/** Canal próprio do balão e notificação com texto genérico, sem conteúdo do rascunho. */
object OverlayNotifications {
    const val CHANNEL_ID = "promptlens_overlay"
    const val SERVICE_NOTIFICATION_ID = 4101
    const val NOTICE_NOTIFICATION_ID = 4102

    fun ensureChannel(context: Context) {
        val manager = context.getSystemService(NotificationManager::class.java)
        if (manager.getNotificationChannel(CHANNEL_ID) != null) return
        val channel = NotificationChannel(
            CHANNEL_ID,
            context.getString(R.string.overlay_channel_name),
            NotificationManager.IMPORTANCE_LOW,
        ).apply {
            description = context.getString(R.string.overlay_channel_desc)
            setShowBadge(false)
        }
        manager.createNotificationChannel(channel)
    }

    /** Notificação do serviço em primeiro plano. Ações: Abrir e Desligar, ambas com PendingIntent explícito. */
    fun serviceNotification(context: Context, activity: OverlayActivity): Notification {
        val text = context.getString(textFor(activity))
        return NotificationCompat.Builder(context, CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_stat_lens)
            .setContentTitle(context.getString(R.string.app_name))
            .setContentText(text)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setSilent(true)
            .setCategory(NotificationCompat.CATEGORY_SERVICE)
            .setContentIntent(openAppIntent(context))
            .addAction(0, context.getString(R.string.overlay_action_open), openAppIntent(context))
            .addAction(0, context.getString(R.string.overlay_action_off), turnOffIntent(context))
            .build()
    }

    /** Aviso único ao desligar com melhoria em andamento. Não cancela a tarefa. */
    fun noticeIfRunning(context: Context, text: String) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            return
        }
        ensureChannel(context)
        val notification = NotificationCompat.Builder(context, CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_stat_lens)
            .setContentTitle(context.getString(R.string.app_name))
            .setContentText(text)
            .setAutoCancel(true)
            .setContentIntent(openAppIntent(context))
            .build()
        NotificationManagerCompat.from(context).notify(NOTICE_NOTIFICATION_ID, notification)
    }

    fun cancelService(context: Context) {
        NotificationManagerCompat.from(context).cancel(SERVICE_NOTIFICATION_ID)
    }

    /** Abre o app na área Início, pela mesma rota que o Intent extra do MainActivity já aceita. */
    fun openAppIntent(context: Context): PendingIntent {
        val intent = Intent(context, MainActivity::class.java)
            .putExtra(LensDestination.EXTRA_ROUTE, LensDestination.Inicio.id)
            .addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_NEW_TASK)
        return PendingIntent.getActivity(context, REQUEST_OPEN, intent, PENDING_FLAGS)
    }

    private fun turnOffIntent(context: Context): PendingIntent {
        val intent = OverlayService.turnOffIntent(context)
        return PendingIntent.getService(context, REQUEST_OFF, intent, PENDING_FLAGS)
    }

    private fun textFor(activity: OverlayActivity): Int = when (activity) {
        OverlayActivity.Idle -> R.string.overlay_notif_idle
        OverlayActivity.Running -> R.string.overlay_notif_running
        OverlayActivity.Done -> R.string.overlay_notif_done
        OverlayActivity.Failed -> R.string.overlay_notif_failed
    }

    private const val REQUEST_OPEN = 1
    private const val REQUEST_OFF = 2
    private const val PENDING_FLAGS = PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
}
