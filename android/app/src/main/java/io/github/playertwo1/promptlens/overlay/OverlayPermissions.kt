package io.github.playertwo1.promptlens.overlay

import android.Manifest
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.provider.Settings
import androidx.core.content.ContextCompat
import androidx.core.net.toUri

/** Consultas de permissão. Nenhuma concede nada: só leem o estado atual. */
object OverlayPermissions {
    fun canDrawOverlays(context: Context): Boolean = Settings.canDrawOverlays(context)

    /** Tela do sistema para liberar a sobreposição deste app. */
    fun overlaySettingsIntent(context: Context): Intent =
        Intent(Settings.ACTION_MANAGE_OVERLAY_PERMISSION, "package:${context.packageName}".toUri())

    /** POST_NOTIFICATIONS só existe como pedido separado a partir da API 33. */
    fun needsNotificationPermission(): Boolean = Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU

    fun notificationsGranted(context: Context): Boolean =
        !needsNotificationPermission() ||
            ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) ==
            PackageManager.PERMISSION_GRANTED
}
