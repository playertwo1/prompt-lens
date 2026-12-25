package io.github.playertwo1.promptlens.ui.agent

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.selection.selectable
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AccountStatus
import io.github.playertwo1.promptlens.agent.AgentFailure
import io.github.playertwo1.promptlens.agent.AgentUseCases
import io.github.playertwo1.promptlens.agent.ChatSession
import io.github.playertwo1.promptlens.agent.ConnectResult
import io.github.playertwo1.promptlens.agent.FunctionChoice
import io.github.playertwo1.promptlens.agent.LoginFlow
import io.github.playertwo1.promptlens.agent.ProviderRegistry
import io.github.playertwo1.promptlens.agent.anthropic.AnthropicApiAdapter
import io.github.playertwo1.promptlens.agent.catalog.CatalogCapableAdapter
import io.github.playertwo1.promptlens.agent.catalog.CatalogState
import io.github.playertwo1.promptlens.agent.gemini.GeminiApiAdapter
import io.github.playertwo1.promptlens.ui.components.LensCard
import io.github.playertwo1.promptlens.ui.components.LensFilterChip
import io.github.playertwo1.promptlens.ui.components.LensListRow
import io.github.playertwo1.promptlens.ui.components.LensNote
import io.github.playertwo1.promptlens.ui.components.LensPrimaryButton
import io.github.playertwo1.promptlens.ui.components.LensProgress
import io.github.playertwo1.promptlens.ui.components.LensSecondaryButton
import io.github.playertwo1.promptlens.ui.components.LensTile
import io.github.playertwo1.promptlens.ui.components.LineField
import io.github.playertwo1.promptlens.ui.editor.LensScreenTitle
import io.github.playertwo1.promptlens.ui.project.GroupHeader
import io.github.playertwo1.promptlens.ui.project.RowArrow
import io.github.playertwo1.promptlens.ui.project.RowDivider
import io.github.playertwo1.promptlens.ui.theme.LensTheme
import kotlinx.coroutines.launch

private const val ANTHROPIC_KEYS_URL = "https://platform.claude.com/settings/keys"

/** O que a tela pode mostrar do catálogo. Só [confirmed] permite escolher um modelo. */
internal data class CatalogView(val loaded: CatalogState.Loaded?, val confirmed: Boolean)

internal fun catalogView(state: CatalogState, last: CatalogState.Loaded?): CatalogView = when (state) {
    is CatalogState.Loaded -> CatalogView(state, confirmed = !state.stale)
    is CatalogState.Offline -> CatalogView(state.cached, confirmed = false)
    CatalogState.Loading -> CatalogView(last, confirmed = false)
    CatalogState.Empty -> CatalogView(null, confirmed = true)
    is CatalogState.Failed -> CatalogView(null, confirmed = false)
}

/**
 * Conversas que precisam de outro modelo, a mais recente de cada um: as da assinatura antiga e, com a lista
 * confirmada, as desta conta cujo modelo saiu do catálogo.
 */
internal fun sessionsWithoutModel(sessions: List<ChatSession>, account: AccountRef, view: CatalogView): List<ChatSession> {
    val available = view.loaded?.models.orEmpty().mapTo(HashSet()) { it.id }
    val includeLegacyClaude = account.providerId != GeminiApiAdapter.PROVIDER_ID
    return sessions
        .filter {
            (includeLegacyClaude && it.account.providerId == ProviderRegistry.LEGACY_CLAUDE_ID) ||
                (view.confirmed && it.account == account && it.modelId !in available)
        }
        .sortedByDescending { it.updatedAt }
        .distinctBy { it.account.providerId to it.modelId }
}

/** Catálogo de modelos de uma conta (A13): só lista o que o provedor confirmou. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun ProviderCatalogContent(
    useCases: AgentUseCases,
    providerId: String,
    accountId: String,
    onOpenAccounts: () -> Unit,
    onOpenConversation: (String) -> Unit,
) {
    val adapter = remember(useCases, providerId) {
        useCases.adapters.filterIsInstance<CatalogCapableAdapter>().firstOrNull { it.providerId == providerId }
    }
    val title = when (providerId) {
        AnthropicApiAdapter.PROVIDER_ID -> stringResource(R.string.claude_title)
        GeminiApiAdapter.PROVIDER_ID -> stringResource(R.string.gemini_title)
        else -> adapter?.displayName ?: stringResource(R.string.contas_title)
    }
    LensScreenTitle(text = title)
    if (adapter == null) return
    val accounts by adapter.accounts.collectAsStateWithLifecycle()
    val account = accounts.firstOrNull { it.ref.accountId == accountId }
    if (account == null) {
        LensNote(text = stringResource(R.string.contas_chosen_unavailable))
        return
    }
    val providerLabel = when (providerId) {
        AnthropicApiAdapter.PROVIDER_ID -> stringResource(R.string.claude_provider)
        GeminiApiAdapter.PROVIDER_ID -> stringResource(R.string.gemini_provider)
        else -> adapter.displayName
    }
    val emptyMessage = when (providerId) {
        GeminiApiAdapter.PROVIDER_ID -> stringResource(R.string.gemini_empty)
        else -> stringResource(R.string.claude_empty)
    }
    val ref = account.ref
    val scope = rememberCoroutineScope()
    val state by remember(ref) { adapter.catalogState(ref) }.collectAsStateWithLifecycle()
    var last by remember(ref) { mutableStateOf<CatalogState.Loaded?>(null) }
    val sessions by useCases.store.sessions.collectAsStateWithLifecycle()
    var function by rememberSaveable { mutableIntStateOf(0) }
    val improve = function == 1
    val swarm = function == 2
    val choice by when {
        improve -> useCases.improveChoiceFlow()
        swarm -> useCases.swarmChoiceFlow()
        else -> useCases.conversationChoiceFlow()
    }.collectAsStateWithLifecycle()
    LaunchedEffect(ref) { useCases.modelsOf(ref) }
    LaunchedEffect(state) { (state as? CatalogState.Loaded)?.let { last = it } }
    val ready = account.status == AccountStatus.Ready
    val view = catalogView(state, last).let { if (ready) it else it.copy(confirmed = false) }

    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        LensFilterChip(
            label = stringResource(R.string.contas_function_agent),
            selected = function == 0,
            onClick = { function = 0 },
            icon = R.drawable.ic_nav_chat,
        )
        LensFilterChip(
            label = stringResource(R.string.contas_segment_improve),
            selected = improve,
            onClick = { function = 1 },
        )
        LensFilterChip(
            label = stringResource(R.string.shortcut_swarm),
            selected = swarm,
            onClick = { function = 2 },
            icon = R.drawable.ic_grid,
        )
    }
    LensListRow(
        headline = account.displayName,
        supporting = listOfNotNull(providerLabel, account.detail).distinct().joinToString(" · "),
        leading = { LensTile(R.drawable.ic_user) },
        trailing = { RowArrow() },
        onClick = onOpenAccounts,
        horizontalPadding = 0.dp,
    )

    val fetchedAt = view.loaded?.fetchedAt?.takeIf { it > 0L }
    GroupHeader(stringResource(R.string.claude_catalog), fetchedAt?.let { fetchTime(it) })
    CatalogNotice(if (ready) state else CatalogState.Failed(AgentFailure.ReauthRequired), emptyMessage)
    view.loaded?.models.orEmpty().forEachIndexed { index, model ->
        if (index > 0) RowDivider()
        val selected = choice.account == ref && choice.modelId == model.id
        val status = when {
            selected && improve -> R.string.claude_selected_improve
            selected && swarm -> R.string.claude_selected_swarm
            selected -> R.string.claude_selected_chat
            !view.confirmed -> R.string.claude_unconfirmed
            improve -> R.string.claude_available_improve
            swarm -> R.string.claude_available_swarm
            else -> R.string.claude_available_chat
        }
        LensListRow(
            headline = model.name,
            supporting = stringResource(status),
            leading = {
                LensTile(
                    icon = if (selected) R.drawable.ic_check else R.drawable.ic_spark,
                    tint = if (view.confirmed) LensTheme.colors.text else LensTheme.colors.textSecondary,
                )
            },
            trailing = if (view.confirmed) ({ RowArrow() }) else null,
            modifier = Modifier.selectable(selected, enabled = view.confirmed, role = Role.RadioButton) {
                val next = FunctionChoice(ref, model.id)
                when {
                    improve -> useCases.setImproveChoice(next)
                    swarm -> useCases.setSwarmChoice(next)
                    else -> useCases.setConversationChoice(next)
                }
            },
            horizontalPadding = 0.dp,
        )
    }

    val orphans = sessionsWithoutModel(sessions, ref, view)
    if (orphans.isNotEmpty()) {
        Spacer(Modifier.height(8.dp))
        GroupHeader(stringResource(R.string.claude_previous))
        orphans.forEachIndexed { index, session ->
            if (index > 0) RowDivider()
            LensListRow(
                headline = session.modelName,
                supporting = stringResource(R.string.claude_replace),
                leading = { LensTile(R.drawable.ic_clock) },
                trailing = { RowArrow() },
                onClick = { onOpenConversation(session.id) },
                horizontalPadding = 0.dp,
            )
        }
    }
    LensSecondaryButton(
        text = stringResource(R.string.claude_refresh),
        onClick = { scope.launch { adapter.refreshModels(ref) } },
        enabled = state != CatalogState.Loading,
        icon = R.drawable.ic_bars,
        modifier = Modifier.padding(top = 20.dp, bottom = 16.dp),
    )
}

@Composable
private fun CatalogNotice(state: CatalogState, emptyMessage: String) {
    val spaced = Modifier.padding(vertical = 8.dp)
    when (state) {
        CatalogState.Loading -> LensProgress(fraction = null, modifier = spaced)
        CatalogState.Empty -> LensNote(emptyMessage, spaced)
        is CatalogState.Offline -> LensNote(
            stringResource(if (state.cached == null) R.string.failure_offline else R.string.claude_offline_cached),
            spaced,
            LensTheme.colors.approval,
        )
        is CatalogState.Failed -> LensNote(
            stringResource(agentFailureMessage(state.failure)),
            spaced,
            LensTheme.colors.error,
        )
        is CatalogState.Loaded ->
            if (state.stale) LensNote(stringResource(R.string.claude_stale), spaced, LensTheme.colors.approval)
    }
}

/** Hora da lista; com o dia quando não é de hoje. */
@Composable
private fun fetchTime(at: Long): String {
    val now = System.currentTimeMillis()
    return if (dayGroup(at, now) == DayGroup.Today) clockTime(at) else "${dayName(at, now)} ${clockTime(at)}"
}

/**
 * Entrada da chave da API. A chave fica só na memória desta tela: nunca vai ao estado salvo, e o campo
 * é limpo assim que ela é entregue para validação.
 */
@Composable
internal fun ClaudeKeyCard(
    adapter: AnthropicApiAdapter,
    onConnected: (AccountRef) -> Unit,
    onCancel: () -> Unit,
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var key by remember { mutableStateOf("") }
    var checking by remember { mutableStateOf(false) }
    var failure by remember { mutableStateOf<AgentFailure?>(null) }
    val canSubmit = key.isNotBlank() && !checking
    val submitKey = {
        if (canSubmit) {
            val typed = key
            key = ""
            failure = null
            checking = true
            scope.launch {
                when (val result = adapter.connectKey(typed)) {
                    is ConnectResult.Connected -> onConnected(result.account.ref)
                    is ConnectResult.Failed -> failure = result.failure
                    else -> Unit
                }
                checking = false
            }
        }
    }
    LensCard(modifier = Modifier.padding(vertical = 8.dp)) {
        Column(modifier = Modifier.fillMaxWidth()) {
            Text(stringResource(R.string.claude_key_body), style = LensTheme.type.body, color = LensTheme.colors.text)
            TextButton(shape = RectangleShape, contentPadding = PaddingValues(0.dp), onClick = {
                if (!LoginFlow.openBrowser(context, ANTHROPIC_KEYS_URL)) failure = AgentFailure.BrowserUnavailable
            }) { Text(stringResource(R.string.claude_key_open)) }
            LineField(
                value = key,
                onChange = { key = it },
                label = stringResource(R.string.claude_key_label),
                secret = true,
                enabled = !checking,
                onDone = submitKey,
            )
            failure?.let {
                val message = if (it == AgentFailure.ReauthRequired) R.string.claude_key_rejected else agentFailureMessage(it)
                LensNote(stringResource(message), Modifier.padding(top = 12.dp), LensTheme.colors.error)
            }
            if (checking) LensProgress(fraction = null, modifier = Modifier.padding(top = 12.dp))
            LensPrimaryButton(
                text = stringResource(R.string.claude_key_use),
                onClick = submitKey,
                enabled = canSubmit,
                modifier = Modifier.padding(top = 12.dp),
            )
            Row { TextButton(onClick = onCancel, contentPadding = PaddingValues(0.dp)) { Text(stringResource(R.string.action_cancel)) } }
        }
    }
}

/**
 * Entrada da chave da API Gemini (Google AI Studio). A chave fica só na memória desta tela: nunca vai
 * ao estado salvo, e o campo é limpo assim que ela é entregue para validação.
 */
@Composable
internal fun GeminiKeyCard(
    adapter: GeminiApiAdapter,
    onConnected: (AccountRef) -> Unit,
    onCancel: () -> Unit,
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var key by remember { mutableStateOf("") }
    var checking by remember { mutableStateOf(false) }
    var failure by remember { mutableStateOf<AgentFailure?>(null) }
    val canSubmit = key.isNotBlank() && !checking
    val submitKey = {
        if (canSubmit) {
            val typed = key
            key = ""
            failure = null
            checking = true
            scope.launch {
                when (val result = adapter.connectKey(typed)) {
                    is ConnectResult.Connected -> onConnected(result.account.ref)
                    is ConnectResult.Failed -> failure = result.failure
                    else -> Unit
                }
                checking = false
            }
        }
    }
    LensCard(modifier = Modifier.padding(vertical = 8.dp)) {
        Column(modifier = Modifier.fillMaxWidth()) {
            Text(stringResource(R.string.gemini_key_body), style = LensTheme.type.body, color = LensTheme.colors.text)
            TextButton(shape = RectangleShape, contentPadding = PaddingValues(0.dp), onClick = {
                if (!LoginFlow.openBrowser(context, GeminiApiAdapter.AI_STUDIO_KEYS_URL)) failure = AgentFailure.BrowserUnavailable
            }) { Text(stringResource(R.string.gemini_key_open)) }
            LineField(
                value = key,
                onChange = { key = it },
                label = stringResource(R.string.claude_key_label),
                secret = true,
                enabled = !checking,
                onDone = submitKey,
            )
            failure?.let {
                val message = if (it == AgentFailure.ReauthRequired) R.string.gemini_key_rejected else agentFailureMessage(it)
                LensNote(stringResource(message), Modifier.padding(top = 12.dp), LensTheme.colors.error)
            }
            if (checking) LensProgress(fraction = null, modifier = Modifier.padding(top = 12.dp))
            LensPrimaryButton(
                text = stringResource(R.string.claude_key_use),
                onClick = submitKey,
                enabled = canSubmit,
                modifier = Modifier.padding(top = 12.dp),
            )
            Row { TextButton(onClick = onCancel, contentPadding = PaddingValues(0.dp)) { Text(stringResource(R.string.action_cancel)) } }
        }
    }
}
