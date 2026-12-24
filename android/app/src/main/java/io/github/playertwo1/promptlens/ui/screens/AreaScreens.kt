package io.github.playertwo1.promptlens.ui.screens

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.res.pluralStringResource
import io.github.playertwo1.promptlens.ui.components.LensSegmented
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.agent.AgentUseCases
import io.github.playertwo1.promptlens.github.GitHubAccountState
import io.github.playertwo1.promptlens.overlay.OverlayPermissions
import io.github.playertwo1.promptlens.overlay.OverlayService
import io.github.playertwo1.promptlens.settings.SettingsStore
import io.github.playertwo1.promptlens.swarm.SwarmHub
import io.github.playertwo1.promptlens.ui.components.LensCaption
import io.github.playertwo1.promptlens.ui.components.LensEmptyState
import io.github.playertwo1.promptlens.ui.components.LensListRow
import io.github.playertwo1.promptlens.ui.components.LensSectionTitle
import io.github.playertwo1.promptlens.ui.components.LensSubHeader
import io.github.playertwo1.promptlens.ui.components.LensTile
import io.github.playertwo1.promptlens.ui.editor.LensRowDivider
import io.github.playertwo1.promptlens.ui.editor.LensScreenTitle
import io.github.playertwo1.promptlens.ui.theme.LensTheme
import io.github.playertwo1.promptlens.ui.theme.ThemeMode

/**
 * Área ainda sem dados nesta entrega. Mostra estado vazio honesto, nunca exemplos de produção.
 */
@Composable
fun EmptyAreaScreen(
    title: String,
    emptyTitle: String,
    emptyBody: String,
    icon: Int,
    modifier: Modifier = Modifier,
) {
    Column(
        modifier = modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(start = 20.dp, end = 20.dp, bottom = 14.dp),
    ) {
        LensScreenTitle(text = title)
        LensEmptyState(icon = icon, title = emptyTitle, body = emptyBody)
    }
}

/** Configurações: aparência, balão e contas. Contas ainda não têm provedor nesta versão. */
@Composable
fun SettingsScreen(
    onOpenAppearance: () -> Unit,
    settings: SettingsStore,
    modifier: Modifier = Modifier,
    onOpenBubble: () -> Unit = {},
    agents: AgentUseCases? = null,
    onOpenAccounts: () -> Unit = {},
    swarm: SwarmHub? = null,
    onOpenGitHub: () -> Unit = {},
    githubAccountState: GitHubAccountState = GitHubAccountState(),
) {
    val readyCount by (agents?.readyAccounts() ?: kotlinx.coroutines.flow.flowOf(emptyList()))
        .collectAsStateWithLifecycle(initialValue = emptyList())
    val mode by settings.themeMode.collectAsStateWithLifecycle()
    val context = androidx.compose.ui.platform.LocalContext.current
    var canDrawOverlays by remember { mutableStateOf(OverlayPermissions.canDrawOverlays(context)) }
    LifecycleEventEffect(Lifecycle.Event.ON_RESUME) {
        canDrawOverlays = OverlayPermissions.canDrawOverlays(context)
    }
    val bubbleRunning by OverlayService.isRunning.collectAsStateWithLifecycle()
    val bubbleSupporting = when {
        !canDrawOverlays -> stringResource(R.string.settings_bubble_denied)
        bubbleRunning -> stringResource(R.string.settings_bubble_on)
        else -> stringResource(R.string.settings_bubble_off)
    }
    val githubSupporting = when {
        githubAccountState.isConnected -> stringResource(
            R.string.github_account_label,
            githubAccountState.account?.login.orEmpty(),
        )
        githubAccountState.deviceCodePrompt != null || githubAccountState.isConnecting ->
            stringResource(R.string.github_device_code_waiting)
        else -> stringResource(R.string.github_sign_in_browser)
    }
    Column(
        modifier = modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(start = 20.dp, end = 20.dp, bottom = 14.dp),
    ) {
        LensScreenTitle(text = stringResource(R.string.settings_title))
        LensSectionTitle(text = stringResource(R.string.settings_section_appearance))
        LensListRow(
            headline = stringResource(R.string.settings_theme),
            supporting = stringResource(themeLabel(mode)),
            leading = { LensTile(icon = R.drawable.ic_spark) },
            trailing = { ChevronIcon() },
            onClick = onOpenAppearance,
        )
        LensListRow(
            headline = stringResource(R.string.settings_bubble),
            supporting = bubbleSupporting,
            leading = { LensTile(icon = R.drawable.ic_nav_home) },
            trailing = { ChevronIcon() },
            onClick = onOpenBubble,
        )
        if (agents != null) RetentionSection(settings = settings, agents = agents, swarm = swarm)
        LensSectionTitle(text = stringResource(R.string.settings_section_accounts))
        LensListRow(
            headline = stringResource(R.string.settings_accounts),
            supporting = if (readyCount.isEmpty()) {
                stringResource(R.string.settings_accounts_empty)
            } else {
                stringResource(R.string.settings_accounts_ready, readyCount.size)
            },
            leading = { LensTile(icon = R.drawable.ic_user) },
            trailing = { ChevronIcon() },
            onClick = onOpenAccounts,
        )
        LensListRow(
            headline = stringResource(R.string.github_title),
            supporting = githubSupporting,
            leading = { LensTile(icon = R.drawable.ic_nav_folder) },
            trailing = { ChevronIcon() },
            onClick = onOpenGitHub,
        )
        Spacer(Modifier.height(4.dp))
        LensCaption(stringResource(R.string.settings_accounts_note))
    }
}

private val RetentionOptions = listOf(0, 30, 90, 365)

/** Prazo das conversas paradas. Encurtar o prazo mostra quantas serão apagadas antes de apagar. */
@Composable
private fun RetentionSection(settings: SettingsStore, agents: AgentUseCases, swarm: SwarmHub?) {
    val days by settings.historyRetentionDays.collectAsStateWithLifecycle()
    var pending by remember { mutableStateOf<Pair<Int, Int>?>(null) }
    LensSectionTitle(text = stringResource(R.string.settings_section_conversations))
    LensCaption(stringResource(R.string.settings_retention_note))
    Spacer(Modifier.height(8.dp))
    LensSegmented(
        options = listOf(
            stringResource(R.string.settings_retention_never),
            stringResource(R.string.settings_retention_30),
            stringResource(R.string.settings_retention_90),
            stringResource(R.string.settings_retention_365),
        ),
        selectedIndex = RetentionOptions.indexOf(days).coerceAtLeast(0),
        onSelect = { index ->
            val next = RetentionOptions[index]
            val expired = agents.store.expiredCount(next) + (swarm?.expiredCount(next) ?: 0)
            if (expired > 0) pending = next to expired else settings.setHistoryRetentionDays(next)
        },
    )
    pending?.let { (next, expired) ->
        AlertDialog(
            onDismissRequest = { pending = null },
            title = { Text(stringResource(R.string.settings_retention_confirm_title)) },
            text = { Text(pluralStringResource(R.plurals.settings_retention_confirm_body, expired, expired)) },
            confirmButton = {
                TextButton(onClick = {
                    pending = null
                    settings.setHistoryRetentionDays(next)
                    agents.store.applyRetention(next)
                    swarm?.applyRetention(next)
                }) { Text(stringResource(R.string.conversa_delete_confirm)) }
            },
            dismissButton = { TextButton(onClick = { pending = null }) { Text(stringResource(R.string.action_cancel)) } },
        )
    }
}

/** Tema manual: Sistema, Claro ou Escuro. A escolha é salva em SharedPreferences. */
@Composable
fun AppearanceScreen(
    settings: SettingsStore,
    modifier: Modifier = Modifier,
) {
    val mode by settings.themeMode.collectAsStateWithLifecycle()
    // Tela empilhada: rolagem e margem externa vêm do DetailFrame.
    Column(
        modifier = modifier.fillMaxWidth(),
    ) {
        LensScreenTitle(text = stringResource(R.string.appearance_title))
        ThemeMode.entries.forEachIndexed { index, option ->
            if (index > 0) LensRowDivider()
            val selected = option == mode
            LensListRow(
                headline = stringResource(themeLabel(option)),
                supporting = stringResource(themeDescription(option)),
                leading = { LensTile(icon = themeIcon(option)) },
                trailing = {
                    if (selected) {
                        androidx.compose.material3.Icon(
                            painter = painterResource(R.drawable.ic_check),
                            contentDescription = stringResource(R.string.modes_selected_cd),
                            tint = LensTheme.colors.success,
                            modifier = androidx.compose.ui.Modifier.height(18.dp),
                        )
                    }
                },
                onClick = { settings.setThemeMode(option) },
            )
        }
    }
}

@Composable
private fun ChevronIcon() {
    androidx.compose.material3.Icon(
        painter = painterResource(R.drawable.ic_arrow_right),
        contentDescription = null,
        tint = LensTheme.colors.textSecondary,
        modifier = Modifier.height(16.dp),
    )
}

internal fun themeLabel(mode: ThemeMode): Int = when (mode) {
    ThemeMode.System -> R.string.theme_system
    ThemeMode.Light -> R.string.theme_light
    ThemeMode.Dark -> R.string.theme_dark
}

internal fun themeDescription(mode: ThemeMode): Int = when (mode) {
    ThemeMode.System -> R.string.theme_system_desc
    ThemeMode.Light -> R.string.theme_light_desc
    ThemeMode.Dark -> R.string.theme_dark_desc
}

internal fun themeIcon(mode: ThemeMode): Int = when (mode) {
    ThemeMode.System -> R.drawable.ic_nav_settings
    ThemeMode.Light -> R.drawable.ic_spark
    ThemeMode.Dark -> R.drawable.ic_eye
}
