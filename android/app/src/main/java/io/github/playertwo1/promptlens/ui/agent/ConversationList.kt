package io.github.playertwo1.promptlens.ui.agent

import androidx.annotation.StringRes
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.agent.AgentUseCases
import io.github.playertwo1.promptlens.agent.ChatSession
import io.github.playertwo1.promptlens.agent.MessageState
import io.github.playertwo1.promptlens.agent.history.HistoryStatus
import io.github.playertwo1.promptlens.agent.history.foldForSearch
import io.github.playertwo1.promptlens.ui.components.LensCaption
import io.github.playertwo1.promptlens.ui.components.LensEmptyState
import io.github.playertwo1.promptlens.ui.components.LensFilterChip
import io.github.playertwo1.promptlens.ui.components.LensIconButton
import io.github.playertwo1.promptlens.ui.components.LensListRow
import io.github.playertwo1.promptlens.ui.components.LensNote
import io.github.playertwo1.promptlens.ui.components.LensPrimaryButton
import io.github.playertwo1.promptlens.ui.components.LensProgress
import io.github.playertwo1.promptlens.ui.components.LensSecondaryButton
import io.github.playertwo1.promptlens.ui.components.LensTile
import io.github.playertwo1.promptlens.ui.editor.LensRowDivider
import io.github.playertwo1.promptlens.ui.editor.LensScreenTitle
import io.github.playertwo1.promptlens.ui.swarm.LocalSwarmHost
import io.github.playertwo1.promptlens.ui.swarm.RunningSwarmCard
import io.github.playertwo1.promptlens.ui.swarm.SwarmRunRow
import io.github.playertwo1.promptlens.ui.swarm.ongoingRun
import io.github.playertwo1.promptlens.ui.theme.LensTheme
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

private const val SEARCH_DELAY_MS = 200L

/** Aviso sobre o histórico do aparelho; nulo quando está tudo certo. */
@StringRes
internal fun historyNotice(status: HistoryStatus): Int? = when (status) {
    HistoryStatus.Quarantined -> R.string.history_quarantined
    HistoryStatus.NewerVersion -> R.string.history_newer_version
    HistoryStatus.Unreadable -> R.string.history_unreadable
    HistoryStatus.WriteFailed -> R.string.history_write_failed
    HistoryStatus.Loading, HistoryStatus.Ready -> null
}

/** Conversas (A01): recentes, favoritas ou de um projeto, com busca, e os enxames. Nenhum exemplo. */
@Composable
fun AgentesContent(
    useCases: AgentUseCases,
    onOpenConversation: (String) -> Unit,
    onOpenAccounts: () -> Unit,
) {
    val sessions by useCases.store.sessions.collectAsStateWithLifecycle()
    val status by useCases.store.historyStatus.collectAsStateWithLifecycle()
    val ready by useCases.readyAccounts().collectAsStateWithLifecycle(initialValue = emptyList())
    val scope = rememberCoroutineScope()
    var onlyFavorites by rememberSaveable { mutableStateOf(false) }
    var projectId by rememberSaveable { mutableStateOf<String?>(null) }
    var query by rememberSaveable { mutableStateOf("") }
    var found by remember { mutableStateOf<Set<String>>(emptySet()) }
    LaunchedEffect(query, sessions.size) {
        if (query.isBlank()) {
            found = emptySet()
        } else {
            delay(SEARCH_DELAY_MS)
            found = useCases.store.searchHistory(query)
        }
    }
    val projects = remember(sessions) {
        sessions.mapNotNull { s -> s.projectId?.let { it to (s.projectName ?: it) } }.distinctBy { it.first }
    }
    val visible = remember(sessions, onlyFavorites, projectId, query, found) {
        val needle = foldForSearch(query.trim())
        sessions.filter { s ->
            (!onlyFavorites || s.favorite) &&
                (projectId == null || s.projectId == projectId) &&
                (needle.isEmpty() || s.id in found || needle in foldForSearch("${s.title} ${s.projectName.orEmpty()}"))
        }
    }
    val now = remember(sessions) { System.currentTimeMillis() }
    val swarm = LocalSwarmHost.current
    val runs = swarm?.hub?.runs?.collectAsStateWithLifecycle()?.value.orEmpty()
    val unreadable = swarm?.hub?.unreadable?.collectAsStateWithLifecycle()?.value ?: 0
    val hasSwarms = runs.isNotEmpty() || unreadable > 0
    var onlySwarms by rememberSaveable { mutableStateOf(false) }
    val showSwarms = onlySwarms && hasSwarms
    val visibleRuns = remember(runs, query) {
        val needle = foldForSearch(query.trim())
        runs.values
            .filter { needle.isEmpty() || needle in foldForSearch("${it.plan.goal} ${it.plan.projectName.orEmpty()}") }
            .sortedByDescending { it.updatedAt }
    }

    fun start(isPrivate: Boolean) {
        scope.launch {
            val id = useCases.newConversation(isPrivate)
            if (id != null) onOpenConversation(id) else onOpenAccounts()
        }
    }

    Column(modifier = Modifier.fillMaxSize().imePadding().padding(start = 20.dp, end = 20.dp, bottom = 14.dp)) {
        LensScreenTitle(text = stringResource(R.string.agents_title))
        historyNotice(status)?.let {
            LensNote(text = stringResource(it), borderColor = LensTheme.colors.approval)
        }
        if (sessions.isNotEmpty() || hasSwarms) {
            SearchField(value = query, onValueChange = { query = it })
            Row(
                modifier = Modifier.fillMaxWidth().padding(top = 10.dp).horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                LensFilterChip(
                    label = stringResource(R.string.agents_filter_recent),
                    selected = !showSwarms && !onlyFavorites && projectId == null,
                    icon = R.drawable.ic_clock,
                    onClick = {
                        onlySwarms = false
                        onlyFavorites = false
                        projectId = null
                    },
                )
                LensFilterChip(
                    label = stringResource(R.string.agents_filter_favorites),
                    selected = !showSwarms && onlyFavorites,
                    icon = R.drawable.ic_star,
                    onClick = {
                        onlyFavorites = showSwarms || !onlyFavorites
                        onlySwarms = false
                    },
                )
                if (hasSwarms) {
                    LensFilterChip(
                        label = stringResource(R.string.agents_filter_swarms),
                        selected = showSwarms,
                        icon = R.drawable.ic_grid,
                        onClick = { onlySwarms = !showSwarms },
                    )
                }
                if (projects.isNotEmpty()) {
                    ProjectFilter(
                        projects = projects,
                        selected = projectId.takeUnless { showSwarms },
                        onSelect = {
                            onlySwarms = false
                            projectId = it
                        },
                    )
                }
            }
        }
        // O destaque é da lista sem recorte: com busca ou filtro ativos, a pessoa procura outra coisa.
        val ongoing = remember(runs) { ongoingRun(runs.values) }
            .takeIf { !showSwarms && !onlyFavorites && projectId == null && query.isBlank() }
        LazyColumn(modifier = Modifier.weight(1f).fillMaxWidth()) {
            if (ongoing != null) {
                item(key = "ongoing-swarm") {
                    RunningSwarmCard(ongoing, onClick = { swarm?.openRun(ongoing.id) }, modifier = Modifier.padding(top = 14.dp))
                }
            }
            when {
                showSwarms -> {
                    if (unreadable > 0) {
                        item {
                            LensNote(
                                text = pluralStringResource(R.plurals.agents_swarms_unreadable, unreadable, unreadable),
                                modifier = Modifier.padding(top = 12.dp),
                                borderColor = LensTheme.colors.approval,
                            )
                        }
                    }
                    if (visibleRuns.isEmpty() && runs.isNotEmpty()) {
                        item {
                            LensEmptyState(
                                icon = R.drawable.ic_search,
                                title = stringResource(R.string.agents_filter_empty_title),
                                body = stringResource(R.string.agents_filter_empty_body),
                            )
                        }
                    }
                    items(visibleRuns, key = { it.id }) { run ->
                        SwarmRunRow(run = run, onClick = { swarm?.openRun(run.id) })
                        LensRowDivider()
                    }
                }
                status == HistoryStatus.Loading && sessions.isEmpty() -> item {
                    Column(
                        modifier = Modifier.padding(top = 24.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        LensProgress(fraction = null)
                        LensCaption(stringResource(R.string.history_loading))
                    }
                }
                sessions.isEmpty() -> item {
                    LensEmptyState(
                        icon = R.drawable.ic_nav_chat,
                        title = stringResource(R.string.agents_empty_title),
                        body = stringResource(if (ready.isEmpty()) R.string.agents_empty_body else R.string.agents_empty_ready_body),
                    )
                }
                visible.isEmpty() -> item {
                    LensEmptyState(
                        icon = R.drawable.ic_search,
                        title = stringResource(R.string.agents_filter_empty_title),
                        body = stringResource(R.string.agents_filter_empty_body),
                    )
                }
                else -> itemsIndexed(visible, key = { _, s -> s.id }) { index, session ->
                    val group = dayGroup(session.updatedAt, now)
                    val first = index == 0 || dayGroup(visible[index - 1].updatedAt, now) != group
                    if (first) {
                        LensCaption(
                            text = stringResource(group.label),
                            modifier = Modifier.padding(top = 18.dp, bottom = 4.dp).semantics { heading() },
                        )
                    } else {
                        LensRowDivider()
                    }
                    SessionRow(session = session, now = now, onClick = { onOpenConversation(session.id) })
                }
            }
        }
        Column(modifier = Modifier.padding(top = 10.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            if (ready.isEmpty()) {
                LensPrimaryButton(
                    text = stringResource(R.string.agents_connect_first),
                    icon = R.drawable.ic_user,
                    onClick = onOpenAccounts,
                )
            } else {
                LensPrimaryButton(
                    text = stringResource(R.string.agents_new_conversation),
                    icon = R.drawable.ic_plus,
                    onClick = { start(isPrivate = false) },
                )
                LensSecondaryButton(
                    text = stringResource(R.string.agents_new_private),
                    icon = R.drawable.ic_lock,
                    onClick = { start(isPrivate = true) },
                )
            }
            swarm?.openStandalone?.let { openSwarm ->
                LensSecondaryButton(
                    text = stringResource(R.string.agents_create_swarm_prompt),
                    icon = R.drawable.ic_grid,
                    onClick = openSwarm,
                )
            }
        }
    }
}

@Composable
private fun SearchField(value: String, onValueChange: (String) -> Unit) {
    val colors = LensTheme.colors
    val label = stringResource(R.string.agents_search_hint)
    OutlinedTextField(
        value = value,
        onValueChange = onValueChange,
        modifier = Modifier.fillMaxWidth().semantics { contentDescription = label },
        singleLine = true,
        shape = LensTheme.shapes.control,
        placeholder = { Text(text = label, style = LensTheme.type.body) },
        leadingIcon = {
            Icon(painter = painterResource(R.drawable.ic_search), contentDescription = null, tint = colors.textSecondary)
        },
        trailingIcon = if (value.isEmpty()) {
            null
        } else {
            {
                LensIconButton(
                    painter = painterResource(R.drawable.ic_close),
                    contentDescription = stringResource(R.string.agents_search_clear),
                    onClick = { onValueChange("") },
                    tint = colors.textSecondary,
                )
            }
        },
        textStyle = LensTheme.type.body.copy(color = colors.text),
        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
        colors = OutlinedTextFieldDefaults.colors(
            focusedBorderColor = colors.accent,
            unfocusedBorderColor = colors.divider,
            focusedContainerColor = colors.surface,
            unfocusedContainerColor = colors.surface,
            cursorColor = colors.accent,
        ),
    )
}

@Composable
private fun ProjectFilter(projects: List<Pair<String, String>>, selected: String?, onSelect: (String?) -> Unit) {
    var open by remember { mutableStateOf(false) }
    Box {
        LensFilterChip(
            label = projects.firstOrNull { it.first == selected }?.second ?: stringResource(R.string.agents_filter_project),
            selected = selected != null,
            icon = R.drawable.ic_nav_folder,
            onClick = { open = true },
        )
        DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
            (listOf<Pair<String?, String>>(null to stringResource(R.string.agents_filter_all_projects)) + projects).forEach { (id, name) ->
                DropdownMenuItem(
                    text = {
                        Text(
                            text = name,
                            style = LensTheme.type.action,
                            fontWeight = if (id == selected) FontWeight.Bold else FontWeight.SemiBold,
                        )
                    },
                    onClick = {
                        open = false
                        onSelect(id)
                    },
                )
            }
        }
    }
}

@Composable
private fun SessionRow(session: ChatSession, now: Long, onClick: () -> Unit) {
    val state = when {
        session.activeRequestId != null -> R.string.agents_state_running
        session.lastState is MessageState.Failed -> R.string.agents_state_failed
        session.lastState == MessageState.Uncertain -> R.string.agents_state_uncertain
        session.lastState == MessageState.Interrupted -> R.string.agents_state_interrupted
        else -> null
    }
    val time = if (dayGroup(session.updatedAt, now) == DayGroup.Today) clockTime(session.updatedAt) else dayName(session.updatedAt, now)
    val supporting = listOfNotNull(
        if (session.isPrivate) stringResource(R.string.conversa_private_chip) else null,
        session.projectName,
        state?.let { stringResource(it) },
        time,
    ).joinToString(" · ")
    LensListRow(
        headline = session.title.ifEmpty { stringResource(R.string.agents_untitled) },
        supporting = supporting,
        horizontalPadding = 0.dp,
        leading = {
            LensTile(
                icon = when {
                    session.isPrivate -> R.drawable.ic_lock
                    session.lastState == MessageState.Interrupted -> R.drawable.ic_clock
                    else -> R.drawable.ic_nav_chat
                },
            )
        },
        trailing = {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                if (session.favorite) {
                    Icon(
                        painter = painterResource(R.drawable.ic_star_filled),
                        contentDescription = stringResource(R.string.agents_favorite_cd),
                        tint = LensTheme.colors.accent,
                        modifier = Modifier.padding(top = 1.dp).then(SmallIcon),
                    )
                }
                ChevronIcon()
            }
        },
        onClick = onClick,
    )
}
