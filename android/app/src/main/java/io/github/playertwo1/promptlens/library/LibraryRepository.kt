package io.github.playertwo1.promptlens.library

import io.github.playertwo1.promptlens.core.QuickLibrary
import io.github.playertwo1.promptlens.core.QuickPrompt
import io.github.playertwo1.promptlens.core.QuickScope
import io.github.playertwo1.promptlens.core.Rule
import io.github.playertwo1.promptlens.core.StarterLanguage
import io.github.playertwo1.promptlens.core.assignSlot
import io.github.playertwo1.promptlens.core.mergeStarterPack
import io.github.playertwo1.promptlens.core.restoreQuickRevision
import io.github.playertwo1.promptlens.core.sanitizeLibrary
import io.github.playertwo1.promptlens.core.sanitizeRules
import io.github.playertwo1.promptlens.core.starterPack
import io.github.playertwo1.promptlens.core.updateQuickPrompt
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import java.util.UUID

/** Situação do arquivo da biblioteca. Escritas são recusadas quando o conteúdo atual não foi lido. */
enum class LibraryStatus { Ready, RecoveredFromCorrupt, UnsupportedVersion, ReadFailed }

data class LibraryState(
    val loaded: Boolean = false,
    val quick: QuickLibrary = QuickLibrary(),
    val rules: List<Rule> = emptyList(),
    val status: LibraryStatus = LibraryStatus.Ready,
    val saveFailed: Boolean = false,
) {
    /** Escrever só quando o conteúdo atual foi lido (ou o arquivo ruim foi preservado). */
    val writable: Boolean
        get() = loaded && (status == LibraryStatus.Ready || status == LibraryStatus.RecoveredFromCorrupt)
}

/**
 * Biblioteca em memória com persistência. Cada mutação atualiza o estado na hora e grava o arquivo
 * em segundo plano, em ordem. Nada do rascunho ou do resultado passa por aqui.
 */
class LibraryRepository(
    private val store: LibraryStore,
    private val scope: CoroutineScope,
    private val ioDispatcher: CoroutineDispatcher = Dispatchers.IO,
    private val now: () -> Long = System::currentTimeMillis,
    private val newId: () -> String = { UUID.randomUUID().toString() },
    /** Idioma do pacote inicial no primeiro uso. Null começa com a biblioteca vazia. */
    private val starterLanguage: (() -> StarterLanguage)? = null,
) {
    private val lock = Any()
    private val writes = Mutex()
    private val _state = MutableStateFlow(LibraryState())
    val state: StateFlow<LibraryState> = _state.asStateFlow()

    /** Lê o arquivo uma vez, fora da thread principal. Chamadas seguintes não relêem. */
    suspend fun load() {
        if (_state.value.loaded) return
        val next = withContext(ioDispatcher) {
            when (val result = store.load()) {
                LoadResult.Missing -> LibraryState(
                    loaded = true,
                    quick = starterLanguage?.let { starterPack(it(), now()) } ?: QuickLibrary(),
                )
                is LoadResult.Loaded -> LibraryState(loaded = true, quick = result.quick, rules = result.rules)
                is LoadResult.Corrupt -> LibraryState(loaded = true, status = LibraryStatus.RecoveredFromCorrupt)
                is LoadResult.FutureVersion -> LibraryState(loaded = true, status = LibraryStatus.UnsupportedVersion)
                LoadResult.ReadFailed -> LibraryState(loaded = true, status = LibraryStatus.ReadFailed)
            }
        }
        synchronized(lock) {
            if (!_state.value.loaded) _state.value = next
        }
    }

    /**
     * Cria (id nulo) ou edita um prompt rápido. Devolve o id salvo, ou null se nada foi gravado.
     * Mantém o slot e a pasta de um prompt existente.
     */
    fun savePrompt(id: String?, title: String, text: String): String? {
        val target = id ?: newId()
        val saved = mutate { current ->
            val prompts = current.quick.prompts.toMutableList()
            val at = now()
            if (id == null) {
                prompts += QuickPrompt(id = target, title = title, text = text, scope = QuickScope.Global, updatedAt = at)
            } else {
                val index = prompts.indexOfFirst { it.id == id }
                if (index < 0) return@mutate null
                prompts[index] = updateQuickPrompt(prompts[index], title = title, text = text, now = at)
            }
            current.copy(quick = current.quick.copy(prompts = prompts))
        }
        return target.takeIf { saved }
    }

    /**
     * Restaura uma revisão anterior de forma não destrutiva, preservando a versão atual no histórico.
     * Devolve o prompt atualizado ou null se o prompt/revisão não existir ou não puder gravar.
     */
    fun restorePromptRevision(id: String, revisionIndex: Int): QuickPrompt? {
        var restored: QuickPrompt? = null
        val saved = mutate { current ->
            val prompts = current.quick.prompts.toMutableList()
            val index = prompts.indexOfFirst { it.id == id }
            if (index < 0) return@mutate null
            val next = restoreQuickRevision(prompts[index], revisionIndex, now()) ?: return@mutate null
            prompts[index] = next
            restored = next
            current.copy(quick = current.quick.copy(prompts = prompts))
        }
        if (!saved) return null
        return _state.value.quick.prompts.firstOrNull { it.id == id } ?: restored
    }

    /** Traz os prompts do pacote inicial que faltam, sem duplicar, trocar textos editados nem tirar slots. */
    fun restoreStarterPack(): Boolean {
        val language = starterLanguage?.invoke() ?: return false
        return mutate { current ->
            val merged = mergeStarterPack(current.quick, language, now())
            if (merged.prompts.size == current.quick.prompts.size) null else current.copy(quick = merged)
        }
    }

    fun deletePrompt(id: String): Boolean = mutate { current ->
        val prompts = current.quick.prompts.filterNot { it.id == id }
        if (prompts.size == current.quick.prompts.size) {
            null
        } else {
            current.copy(quick = current.quick.copy(prompts = prompts))
        }
    }

    /** Fixa o prompt no slot 1..8, ou desafixa com null. Quem ocupava o slot perde a fixação. */
    fun pinPrompt(id: String, slot: Int?): Boolean = mutate { current ->
        val prompts = current.quick.prompts.toMutableList()
        if (!assignSlot(prompts, id, slot, now())) return@mutate null
        current.copy(quick = current.quick.copy(prompts = prompts))
    }

    /** Cria (id nulo) ou edita uma regra global. Texto vazio é recusado. */
    fun saveRule(id: String?, text: String): Boolean = mutate { current ->
        val trimmed = text.trim()
        if (trimmed.isEmpty()) return@mutate null
        val rules = current.rules.toMutableList()
        if (id == null) {
            rules += Rule(id = newId(), text = trimmed)
        } else {
            val index = rules.indexOfFirst { it.id == id }
            if (index < 0) return@mutate null
            rules[index] = rules[index].copy(text = trimmed)
        }
        current.copy(rules = rules)
    }

    fun setRuleEnabled(id: String, enabled: Boolean): Boolean = mutate { current ->
        if (current.rules.none { it.id == id }) return@mutate null
        current.copy(rules = current.rules.map { if (it.id == id) it.copy(enabled = enabled) else it })
    }

    fun deleteRule(id: String): Boolean = mutate { current ->
        val rules = current.rules.filterNot { it.id == id }
        if (rules.size == current.rules.size) null else current.copy(rules = rules)
    }

    /**
     * Aplica uma mudança e grava. Devolve false se nada mudou, se o conteúdo atual não foi lido
     * (proteção contra sobrescrever dados) ou se a mudança é inválida.
     */
    private fun mutate(transform: (LibraryState) -> LibraryState?): Boolean {
        synchronized(lock) {
            val current = _state.value
            if (!current.writable) return false
            val changed = transform(current) ?: return false
            _state.value = changed.copy(
                quick = sanitizeLibrary(changed.quick),
                rules = sanitizeRules(changed.rules),
            )
        }
        scope.launch(ioDispatcher) {
            writes.withLock {
                val latest = _state.value
                val ok = store.save(latest.quick, latest.rules)
                _state.update { it.copy(saveFailed = !ok) }
            }
        }
        return true
    }
}
