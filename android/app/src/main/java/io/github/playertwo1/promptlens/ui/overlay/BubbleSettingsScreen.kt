package io.github.playertwo1.promptlens.ui.overlay

import android.Manifest
import android.app.Activity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.editor.EditorSession
import io.github.playertwo1.promptlens.editor.ImproveState
import io.github.playertwo1.promptlens.overlay.OverlayService
import io.github.playertwo1.promptlens.overlay.OverlayPermissions
import io.github.playertwo1.promptlens.overlay.OverlayPrefs
import io.github.playertwo1.promptlens.ui.components.LensCaption
import io.github.playertwo1.promptlens.ui.components.LensCard
import io.github.playertwo1.promptlens.ui.components.LensNote
import io.github.playertwo1.promptlens.ui.components.LensPrimaryButton
import io.github.playertwo1.promptlens.ui.components.LensSecondaryButton
import io.github.playertwo1.promptlens.ui.components.LensTile
import io.github.playertwo1.promptlens.ui.editor.LensScreenTitle
import io.github.playertwo1.promptlens.ui.theme.LensTheme

/** Rota da tela Balão, empilhada dentro de Configurações. */
const val BUBBLE_ROUTE = "configuracoes/balao"

/**
 * Tela Balão (Configurações e primeiro acesso). Três estados: sem permissão e nunca pedida
 * (explicação), negada depois de pedir (tela 52) e ativa (ligar ou desligar).
 * A permissão é reconsultada em ON_RESUME, porque ela é concedida em outra tela do sistema.
 * POST_NOTIFICATIONS é pedida à parte a partir da API 33; a negativa não impede o balão.
 */
@Composable
fun BubbleSettingsScreen(
    session: EditorSession,
    onBack: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val context = LocalContext.current
    val activity = context as? Activity
    val prefs = remember(context) { OverlayPrefs(context) }
    var granted by remember { mutableStateOf(OverlayPermissions.canDrawOverlays(context)) }
    var asked by remember { mutableStateOf(prefs.overlayAsked) }
    var notifications by remember { mutableStateOf(OverlayPermissions.notificationsGranted(context)) }
    var pendingStart by remember { mutableStateOf(false) }
    val running by OverlayService.isRunning.collectAsStateWithLifecycle()
    val editor by session.state.collectAsStateWithLifecycle()
    val improving = editor.operation is ImproveState.Running

    fun startBubble() {
        pendingStart = false
        // Ligado uma vez, a permissão faltante passa a ser "negada" (e não "primeiro acesso") ao revogar.
        prefs.overlayAsked = true
        asked = true
        if (activity != null) OverlayService.start(activity)
    }

    // Negativa de notificação não impede o balão: o serviço inicia de qualquer forma.
    val notificationLauncher = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {
        notifications = OverlayPermissions.notificationsGranted(context)
        startBubble()
    }

    fun continueEnable() {
        if (OverlayPermissions.needsNotificationPermission() && !OverlayPermissions.notificationsGranted(context)) {
            notificationLauncher.launch(Manifest.permission.POST_NOTIFICATIONS)
        } else {
            startBubble()
        }
    }

    fun enable() {
        prefs.overlayAsked = true
        asked = true
        if (granted) {
            continueEnable()
        } else {
            pendingStart = true
            context.startActivity(OverlayPermissions.overlaySettingsIntent(context))
        }
    }

    fun openSystemSettings() {
        context.startActivity(OverlayPermissions.overlaySettingsIntent(context))
    }

    LifecycleEventEffect(Lifecycle.Event.ON_RESUME) {
        granted = OverlayPermissions.canDrawOverlays(context)
        notifications = OverlayPermissions.notificationsGranted(context)
        asked = prefs.overlayAsked
        if (pendingStart && granted) continueEnable()
    }

    // A rolagem e o espaço do teclado vêm do DetailFrame que hospeda a tela: não rolar aqui de novo.
    Column(modifier = modifier.fillMaxWidth()) {
        when {
            granted -> ActiveBubble(
                running = running,
                improving = improving,
                notifications = notifications,
                onTurnOn = { continueEnable() },
                onTurnOff = { context.startService(OverlayService.turnOffIntent(context)) },
            )
            asked -> DeniedBubble(onOpenSettings = ::openSystemSettings, onBack = onBack)
            else -> FirstAccessBubble(onEnable = ::enable, onLater = onBack)
        }
    }
}

@Composable
private fun FirstAccessBubble(onEnable: () -> Unit, onLater: () -> Unit) {
    Column(modifier = Modifier.padding(start = 20.dp, end = 20.dp, bottom = 14.dp)) {
        LensScreenTitle(text = stringResource(R.string.bubble_title))
        Text(
            text = stringResource(R.string.bubble_explain),
            style = LensTheme.type.body,
            color = LensTheme.colors.text,
        )
        Spacer(Modifier.height(20.dp))
        LensPrimaryButton(text = stringResource(R.string.bubble_action_enable), onClick = onEnable)
        Spacer(Modifier.height(8.dp))
        LensSecondaryButton(text = stringResource(R.string.bubble_action_later), onClick = onLater)
    }
}

/** Tela 52: permissão negada depois de pedida. O restante do app continua disponível. */
@Composable
private fun DeniedBubble(onOpenSettings: () -> Unit, onBack: () -> Unit) {
    val colors = LensTheme.colors
    Column(modifier = Modifier.padding(start = 20.dp, end = 20.dp, bottom = 14.dp)) {
        LensScreenTitle(text = stringResource(R.string.bubble_denied_title))
        LensCard {
            Row(verticalAlignment = Alignment.CenterVertically) {
                LensTile(icon = R.drawable.ic_lock, tint = colors.textSecondary)
                Spacer(Modifier.width(12.dp))
                Column {
                    Text(
                        text = stringResource(R.string.bubble_denied_card_title),
                        style = LensTheme.type.action,
                        color = colors.text,
                    )
                    LensCaption(stringResource(R.string.bubble_denied_card_body))
                }
            }
        }
        Spacer(Modifier.height(16.dp))
        Text(
            text = stringResource(R.string.bubble_denied_body),
            style = LensTheme.type.body,
            color = colors.text,
        )
        Spacer(Modifier.height(20.dp))
        LensPrimaryButton(text = stringResource(R.string.bubble_action_open_settings), onClick = onOpenSettings)
        Spacer(Modifier.height(8.dp))
        LensSecondaryButton(text = stringResource(R.string.bubble_action_back), onClick = onBack)
    }
}

@Composable
private fun ActiveBubble(
    running: Boolean,
    improving: Boolean,
    notifications: Boolean,
    onTurnOn: () -> Unit,
    onTurnOff: () -> Unit,
) {
    val colors = LensTheme.colors
    Column(modifier = Modifier.padding(start = 20.dp, end = 20.dp, bottom = 14.dp)) {
        LensScreenTitle(text = stringResource(R.string.bubble_title))
        LensCard {
            Row(verticalAlignment = Alignment.CenterVertically) {
                LensTile(icon = R.drawable.ic_lens, tint = colors.accent)
                Spacer(Modifier.width(12.dp))
                Text(
                    text = stringResource(if (running) R.string.bubble_status_on else R.string.bubble_status_off),
                    style = LensTheme.type.action,
                    color = colors.text,
                )
            }
        }
        Spacer(Modifier.height(16.dp))
        Text(
            text = stringResource(R.string.bubble_explain),
            style = LensTheme.type.body,
            color = colors.textSecondary,
        )
        if (!notifications) {
            Spacer(Modifier.height(12.dp))
            LensCaption(stringResource(R.string.bubble_notif_note))
        }
        if (running && improving) {
            Spacer(Modifier.height(12.dp))
            LensNote(text = stringResource(R.string.bubble_running_note))
        }
        Spacer(Modifier.height(20.dp))
        if (running) {
            // Desligar remove janela e serviço; a melhoria em andamento continua no processo.
            LensSecondaryButton(text = stringResource(R.string.bubble_action_turn_off), onClick = onTurnOff)
        } else {
            LensPrimaryButton(text = stringResource(R.string.bubble_action_turn_on), onClick = onTurnOn)
        }
    }
}
