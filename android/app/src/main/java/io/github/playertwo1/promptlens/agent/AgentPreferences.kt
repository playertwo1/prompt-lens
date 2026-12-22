package io.github.playertwo1.promptlens.agent

import android.content.Context
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

enum class ChoiceSource { Session, Project, Global, None }

data class EffectiveChoice(val choice: FunctionChoice, val source: ChoiceSource)

/**
 * Escolhas do usuário gravadas em SharedPreferences: conta, modelo e esforço de Melhorar, de Conversa e do
 * Enxame, preferências por projeto/sessão, apelidos e contas pausadas.
 * Só identificadores; nenhum token, texto de conversa ou rascunho.
 */
class AgentPreferences(context: Context) {
    private val prefs = context.applicationContext.getSharedPreferences(FILE, Context.MODE_PRIVATE)

    private val _improve = MutableStateFlow(readChoice(KEY_IMPROVE))
    val improve: StateFlow<FunctionChoice> = _improve.asStateFlow()

    private val _conversation = MutableStateFlow(readChoice(KEY_CONVERSATION))
    val conversation: StateFlow<FunctionChoice> = _conversation.asStateFlow()

    private val _swarm = MutableStateFlow(readChoice(KEY_SWARM))
    /** Conta e modelo com que um plano novo do enxame começa. */
    val swarm: StateFlow<FunctionChoice> = _swarm.asStateFlow()

    private val _paused = MutableStateFlow(readPaused())
    val paused: StateFlow<Set<AccountRef>> = _paused.asStateFlow()

    private val _aliases = MutableStateFlow(readAliases())
    val aliases: StateFlow<Map<AccountRef, String>> = _aliases.asStateFlow()

    private val _projectChoices = MutableStateFlow<Map<Pair<String, AgentFunction>, FunctionChoice>>(emptyMap())
    private val _sessionChoices = MutableStateFlow<Map<Pair<String, AgentFunction>, FunctionChoice>>(emptyMap())

    private val _affectedProjects = MutableStateFlow<Set<String>>(emptySet())
    val affectedProjects: StateFlow<Set<String>> = _affectedProjects.asStateFlow()

    fun setImprove(choice: FunctionChoice) {
        writeChoice(KEY_IMPROVE, choice)
        _improve.value = choice
    }

    fun setConversation(choice: FunctionChoice) {
        writeChoice(KEY_CONVERSATION, choice)
        _conversation.value = choice
    }

    fun setSwarm(choice: FunctionChoice) {
        writeChoice(KEY_SWARM, choice)
        _swarm.value = choice
    }

    fun setProjectChoice(projectId: String, function: AgentFunction, choice: FunctionChoice) {
        val key = projectKey(projectId, function)
        writeChoice(key, choice)
        _projectChoices.value = _projectChoices.value + ((projectId to function) to choice)
    }

    fun projectChoice(projectId: String, function: AgentFunction): FunctionChoice {
        val cached = _projectChoices.value[projectId to function]
        if (cached != null) return cached
        return readChoice(projectKey(projectId, function))
    }

    fun setSessionChoice(sessionId: String, function: AgentFunction, choice: FunctionChoice) {
        _sessionChoices.value = _sessionChoices.value + ((sessionId to function) to choice)
    }

    fun sessionChoice(sessionId: String, function: AgentFunction): FunctionChoice? =
        _sessionChoices.value[sessionId to function]

    /** Precedência: sessão > projeto > padrão geral (separando Melhorar e Agente). */
    fun resolveEffectiveChoice(
        function: AgentFunction,
        projectId: String?,
        sessionId: String?,
    ): EffectiveChoice {
        if (sessionId != null) {
            val s = sessionChoice(sessionId, function)
            if (s != null && (s.account != null || s.modelId != null)) {
                return EffectiveChoice(s, ChoiceSource.Session)
            }
        }
        if (projectId != null) {
            val p = projectChoice(projectId, function)
            if (p.account != null || p.modelId != null) {
                return EffectiveChoice(p, ChoiceSource.Project)
            }
        }
        val g = if (function == AgentFunction.Improve) _improve.value else _conversation.value
        return if (g.account != null || g.modelId != null) {
            EffectiveChoice(g, ChoiceSource.Global)
        } else {
            EffectiveChoice(FunctionChoice(null, null), ChoiceSource.None)
        }
    }

    fun setAlias(ref: AccountRef, alias: String) {
        val trimmed = alias.trim()
        val next = if (trimmed.isEmpty()) _aliases.value - ref else _aliases.value + (ref to trimmed)
        prefs.edit().putString(aliasKey(ref), trimmed.ifEmpty { null }).apply()
        _aliases.value = next
    }

    fun aliasFor(ref: AccountRef): String? = _aliases.value[ref]

    fun setPaused(ref: AccountRef, paused: Boolean) {
        val next = if (paused) _paused.value + ref else _paused.value - ref
        prefs.edit().putStringSet(KEY_PAUSED, next.map(::encode).toSet()).apply()
        _paused.value = next
    }

    fun clearAffectedProject(projectId: String) {
        _affectedProjects.value = _affectedProjects.value - projectId
    }

    /** Ao desconectar, a escolha que apontava para a conta volta ao padrão (sem migrar para outra conta) e sinaliza projetos afetados. */
    fun forgetAccount(ref: AccountRef) {
        if (_improve.value.account == ref) setImprove(FunctionChoice(null, null))
        if (_conversation.value.account == ref) setConversation(FunctionChoice(null, null))
        if (_swarm.value.account == ref) setSwarm(FunctionChoice(null, null))
        if (ref in _paused.value) setPaused(ref, paused = false)
        if (ref in _aliases.value) setAlias(ref, "")

        val newlyAffected = mutableSetOf<String>()
        val updatedProjects = _projectChoices.value.toMutableMap()
        for ((k, v) in _projectChoices.value) {
            if (v.account == ref) {
                newlyAffected.add(k.first)
                val cleared = FunctionChoice(null, null)
                updatedProjects[k] = cleared
                writeChoice(projectKey(k.first, k.second), cleared)
            }
        }
        _projectChoices.value = updatedProjects

        val updatedSessions = _sessionChoices.value.toMutableMap()
        for ((k, v) in _sessionChoices.value) {
            if (v.account == ref) {
                updatedSessions.remove(k)
            }
        }
        _sessionChoices.value = updatedSessions

        if (newlyAffected.isNotEmpty()) {
            _affectedProjects.value = _affectedProjects.value + newlyAffected
        }
    }

    private fun projectKey(projectId: String, function: AgentFunction): String =
        "project.$projectId.${function.name.lowercase()}"

    private fun aliasKey(ref: AccountRef): String = "alias.${encode(ref)}"

    private fun readAliases(): Map<AccountRef, String> {
        val result = mutableMapOf<AccountRef, String>()
        for ((k, v) in prefs.all) {
            if (k.startsWith("alias.") && v is String && v.isNotBlank()) {
                val ref = decode(k.removePrefix("alias."))
                if (ref != null) result[ref] = v
            }
        }
        return result
    }

    private fun readChoice(key: String): FunctionChoice {
        val account = prefs.getString("$key.account", null)?.let(::decode)
        return FunctionChoice(
            account = account,
            modelId = prefs.getString("$key.model", null),
            effort = prefs.getString("$key.effort", null),
        )
    }

    private fun writeChoice(key: String, choice: FunctionChoice) {
        prefs.edit()
            .putString("$key.account", choice.account?.let(::encode))
            .putString("$key.model", choice.modelId)
            .putString("$key.effort", choice.effort)
            .apply()
    }

    private fun readPaused(): Set<AccountRef> =
        prefs.getStringSet(KEY_PAUSED, emptySet()).orEmpty().mapNotNull(::decode).toSet()

    private fun encode(ref: AccountRef): String =
        if (ref.organizationId.isNullOrBlank()) {
            "${ref.providerId}|${ref.accountId}"
        } else {
            "${ref.providerId}|${ref.accountId}|${ref.organizationId}"
        }

    private fun decode(value: String): AccountRef? {
        val parts = value.split("|", limit = 3)
        return when {
            parts.size == 2 && parts[0].isNotEmpty() && parts[1].isNotEmpty() ->
                AccountRef(parts[0], parts[1])
            parts.size == 3 && parts[0].isNotEmpty() && parts[1].isNotEmpty() ->
                AccountRef(parts[0], parts[1], parts[2].ifEmpty { null })
            else -> null
        }
    }

    private companion object {
        const val FILE = "promptlens_agentes"
        const val KEY_IMPROVE = "improve"
        const val KEY_CONVERSATION = "conversation"
        const val KEY_SWARM = "swarm"
        const val KEY_PAUSED = "paused"
    }
}
