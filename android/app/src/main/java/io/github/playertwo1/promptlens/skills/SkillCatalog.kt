package io.github.playertwo1.promptlens.skills

import io.github.playertwo1.promptlens.agent.history.Decoded
import io.github.playertwo1.promptlens.agent.history.long
import io.github.playertwo1.promptlens.agent.history.str
import io.github.playertwo1.promptlens.agent.history.strOrNull
import io.github.playertwo1.promptlens.agent.history.versioned
import io.github.playertwo1.promptlens.library.LibraryFile
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.add
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import java.io.IOException
import java.text.Normalizer

/** O que a pessoa vê antes de importar. Nada é gravado até [SkillCatalog.install]. */
data class SkillPreview(
    val skill: Skill,
    /** Skill com o mesmo identificador já guardada. */
    val installed: Skill?,
) {
    val unchanged: Boolean get() = installed != null && installed == skill.copy(source = installed.source)
}

sealed interface SkillImportResult {
    data class Preview(val preview: SkillPreview) : SkillImportResult
    data object Empty : SkillImportResult

    /** O identificador pertence a uma skill do aplicativo. */
    data object ReservedName : SkillImportResult
}

enum class SkillCatalogStatus { Loading, Ready, Recovered, NewerVersion, ReadFailed, SaveFailed }

/** Resultado da comparação entre a referência da conversa e o catálogo atual. */
sealed interface SkillResolution {
    /** A referência bate com a skill utilizável (atual ou anterior fixada). */
    data class Matched(val skill: Skill, val usingPrevious: Boolean = false) : SkillResolution

    /** A skill mudou no catálogo desde que a conversa começou. [previous] só existe se o digest bater. */
    data class Changed(val current: Skill, val previous: Skill?) : SkillResolution

    /** Registro antigo sem digest: versão desconhecida até confirmar uso da atual. */
    data class UnknownVersion(val current: Skill) : SkillResolution

    /** A skill saiu do catálogo ou ficou incompatível. Leitura e exportação continuam. */
    data object Unavailable : SkillResolution
}

data class SkillCatalogState(
    val imported: List<Skill> = emptyList(),
    /** Última versão substituída de cada skill importada, no máximo uma por id. */
    val previous: List<Skill> = emptyList(),
    val status: SkillCatalogStatus = SkillCatalogStatus.Loading,
) {
    val writable: Boolean
        get() = status == SkillCatalogStatus.Ready ||
            status == SkillCatalogStatus.Recovered ||
            status == SkillCatalogStatus.SaveFailed
}

/**
 * Skills do aplicativo e importadas. Importar guarda só o texto: scripts e ferramentas citados nunca são
 * baixados nem executados, e a skill que depende deles fica inativa.
 */
class SkillCatalog(
    private val file: LibraryFile,
    /** Retira segredos do texto importado antes da prévia e do disco. */
    private val mask: (String) -> String = { it },
    private val ioDispatcher: CoroutineDispatcher = Dispatchers.IO,
) {
    private val writes = Mutex()
    private val _state = MutableStateFlow(SkillCatalogState())
    val state: StateFlow<SkillCatalogState> = _state.asStateFlow()

    suspend fun load() = writes.withLock {
        if (_state.value.status != SkillCatalogStatus.Loading) return@withLock
        _state.value = withContext(ioDispatcher) { read() }
    }

    private fun read(): SkillCatalogState {
        val bytes = try {
            file.read()
        } catch (failed: IOException) {
            return SkillCatalogState(status = SkillCatalogStatus.ReadFailed)
        } ?: return SkillCatalogState(status = SkillCatalogStatus.Ready)
        val root = try {
            Json.parseToJsonElement(bytes.toString(Charsets.UTF_8)) as? JsonObject
        } catch (invalid: Exception) {
            null
        }
        return when (val decoded = root?.let(SkillFileCodec::decode) ?: Decoded.Invalid) {
            is Decoded.Ok -> SkillCatalogState(decoded.value.imported, decoded.value.previous, SkillCatalogStatus.Ready)
            is Decoded.Future -> SkillCatalogState(status = SkillCatalogStatus.NewerVersion)
            Decoded.Invalid -> SkillCatalogState(
                status = if (file.quarantine()) SkillCatalogStatus.Recovered else SkillCatalogStatus.ReadFailed,
            )
        }
    }

    fun find(id: String): Skill? = BuiltInSkills.all.firstOrNull { it.id == id } ?: _state.value.imported.firstOrNull { it.id == id }

    fun findPrevious(id: String): Skill? = _state.value.previous.firstOrNull { it.id == id }

    /** Compara a referência da conversa com o catálogo. Com [pinned], aceita a versão anterior se o digest bater. */
    fun resolve(ref: SkillRef, pinned: Boolean = false): SkillResolution {
        val current = find(ref.id)?.takeIf { it.compatible } ?: return SkillResolution.Unavailable
        val digest = ref.digest ?: return SkillResolution.UnknownVersion(current)
        if (current.version == ref.version && current.digest == digest) {
            return SkillResolution.Matched(current, usingPrevious = false)
        }
        val prev = findPrevious(ref.id)?.takeIf { it.compatible && it.digest == digest }
        if (pinned && prev != null) return SkillResolution.Matched(prev, usingPrevious = true)
        return SkillResolution.Changed(current, prev)
    }

    /** Skill pronta para uso, ou nulo se saiu do catálogo, é incompatível ou mudou de versão. */
    fun usable(ref: SkillRef, pinned: Boolean = false): Skill? = (resolve(ref, pinned) as? SkillResolution.Matched)?.skill

    fun preview(text: String, source: String?): SkillImportResult {
        val skill = SkillFileParser.parse(mask(text), source?.let(mask)) ?: return SkillImportResult.Empty
        if (BuiltInSkills.all.any { it.id == skill.id }) return SkillImportResult.ReservedName
        val installed = _state.value.imported.firstOrNull { it.id == skill.id }
        // Texto, cabeçalho ou requisito novo com o mesmo número não pode se passar pela versão já guardada.
        val version = when {
            installed == null -> skill.version
            installed == skill.copy(version = installed.version, source = installed.source) -> maxOf(skill.version, installed.version)
            else -> maxOf(skill.version, installed.version + 1)
        }
        return SkillImportResult.Preview(SkillPreview(skill.copy(version = version), installed))
    }

    /** Guarda a skill mostrada na prévia. Falso se o arquivo não aceitou; o catálogo anterior continua. */
    suspend fun install(preview: SkillPreview): Boolean = change { imported, previous ->
        val replaced = imported.firstOrNull { it.id == preview.skill.id }
        val nextImported = imported.filterNot { it.id == preview.skill.id } + preview.skill
        val nextPrevious = if (replaced != null && (replaced.version != preview.skill.version || replaced.digest != preview.skill.digest)) {
            previous.filterNot { it.id == preview.skill.id } + replaced
        } else {
            previous
        }
        CatalogData(nextImported, nextPrevious)
    }

    /** Remove a skill importada e também sua versão anterior, se houver. */
    suspend fun remove(id: String): Boolean = change { imported, previous ->
        CatalogData(imported.filterNot { it.id == id }, previous.filterNot { it.id == id })
    }

    private suspend fun change(transform: (List<Skill>, List<Skill>) -> CatalogData): Boolean = writes.withLock {
        val current = _state.value
        if (!current.writable) return@withLock false
        val next = transform(current.imported, current.previous)
        val saved = withContext(ioDispatcher) {
            try {
                file.write(SkillFileCodec.encode(next.imported, next.previous).toString().toByteArray())
                true
            } catch (failed: IOException) {
                false
            }
        }
        _state.value = if (saved) {
            SkillCatalogState(next.imported, next.previous, SkillCatalogStatus.Ready)
        } else {
            current.copy(status = SkillCatalogStatus.SaveFailed)
        }
        saved
    }

    companion object {
        const val FILE_NAME = "skills.json"
    }
}

internal data class CatalogData(val imported: List<Skill>, val previous: List<Skill>)

internal object SkillFileCodec {
    private const val SCHEMA = 1

    fun encode(skills: List<Skill>, previous: List<Skill> = emptyList()): JsonObject = buildJsonObject {
        put("schema", SCHEMA)
        put("skills", buildJsonArray { skills.forEach { add(encodeSkill(it)) } })
        if (previous.isNotEmpty()) {
            put("previous", buildJsonArray { previous.forEach { add(encodeSkill(it)) } })
        }
    }

    private fun encodeSkill(s: Skill): JsonObject = buildJsonObject {
        put("id", s.id)
        put("version", s.version)
        put("name", s.name)
        put("description", s.description)
        put("instructions", s.instructions)
        put("license", s.license)
        put("source", s.source)
        put("language", s.language)
        put("blocks", buildJsonArray { s.blocks.forEach { add(it.name) } })
        if (s.whenToUse.isNotEmpty()) put("whenToUse", buildJsonArray { s.whenToUse.forEach { add(it) } })
        if (s.whenNotToUse.isNotEmpty()) put("whenNotToUse", buildJsonArray { s.whenNotToUse.forEach { add(it) } })
        if (s.inputs.isNotEmpty()) put("inputs", buildJsonArray { s.inputs.forEach { add(it) } })
        if (s.outputs.isNotEmpty()) put("outputs", buildJsonArray { s.outputs.forEach { add(it) } })
        if (s.conflictsWith.isNotEmpty()) put("conflictsWith", buildJsonArray { s.conflictsWith.forEach { add(it) } })
        if (!s.userInvocable) put("userInvocable", false)
        if (!s.modelSelectable) put("modelSelectable", false)
        if (s.agentPreload) put("agentPreload", true)
        if (s.supportedTargets.isNotEmpty()) put("supportedTargets", buildJsonArray { s.supportedTargets.forEach { add(it) } })
        if (s.pathPatterns.isNotEmpty()) put("pathPatterns", buildJsonArray { s.pathPatterns.forEach { add(it) } })
        s.scope?.let { put("scope", it) }
        if (s.references.isNotEmpty()) {
            put(
                "references",
                buildJsonArray {
                    s.references.forEach { ref ->
                        add(
                            buildJsonObject {
                                put("id", ref.id)
                                put("title", ref.title)
                                put("content", ref.content)
                                if (ref.keywords.isNotEmpty()) {
                                    put("keywords", buildJsonArray { ref.keywords.forEach { add(it) } })
                                }
                            },
                        )
                    }
                },
            )
        }
    }

    fun decode(root: JsonObject): Decoded<CatalogData> = versioned(root, SCHEMA) { obj ->
        val imported = (obj.getValue("skills") as JsonArray).map { decodeSkill(it as JsonObject) }
        val ids = imported.map { it.id }.toSet()
        val previous = (obj["previous"] as? JsonArray).orEmpty()
            .map { decodeSkill(it as JsonObject) }
            .distinctBy { it.id }
            .filter { it.id in ids }
        CatalogData(imported, previous)
    }

    private fun decodeSkill(s: JsonObject) = Skill(
        id = s.str("id"),
        version = s.long("version").toInt(),
        name = s.str("name"),
        description = s.str("description"),
        group = SkillGroup.Imported,
        origin = SkillOrigin.Imported,
        capability = SkillCapability.GuidesChat,
        instructions = s.str("instructions"),
        license = s.strOrNull("license"),
        source = s.strOrNull("source"),
        language = s.strOrNull("language"),
        blocks = s.strings("blocks").map(SkillBlock::valueOf),
        whenToUse = s.strings("whenToUse"),
        whenNotToUse = s.strings("whenNotToUse"),
        inputs = s.strings("inputs"),
        outputs = s.strings("outputs"),
        conflictsWith = s.strings("conflictsWith"),
        userInvocable = s.boolOrDefault("userInvocable", default = true),
        modelSelectable = s.boolOrDefault("modelSelectable", default = true),
        agentPreload = s.boolOrDefault("agentPreload", default = false),
        supportedTargets = s.strings("supportedTargets").toSet(),
        pathPatterns = s.strings("pathPatterns"),
        scope = s.strOrNull("scope"),
        references = (s["references"] as? JsonArray).orEmpty().mapNotNull { item ->
            val obj = item as? JsonObject ?: return@mapNotNull null
            val id = obj.strOrNull("id")?.takeIf { it.isNotBlank() } ?: return@mapNotNull null
            val content = obj.strOrNull("content") ?: return@mapNotNull null
            SkillReference(
                id = id,
                title = obj.strOrNull("title").orEmpty().ifBlank { id },
                content = content,
                keywords = obj.strings("keywords"),
            )
        },
    )

    private fun JsonObject.boolOrDefault(key: String, default: Boolean): Boolean {
        val raw = (this[key] as? kotlinx.serialization.json.JsonPrimitive)?.content?.lowercase() ?: return default
        return when (raw) {
            "true" -> true
            "false" -> false
            else -> default
        }
    }
}

/** Lê um SKILL.md: cabeçalho opcional entre `---` e instruções. Só texto, nada é executado. */
internal object SkillFileParser {
    const val MAX_CHARS = SkillTextCondenser.MAX_IMPORT_CHARS
    private val SCRIPT = Regex("""(^|[\s`(/])[\w./-]*(scripts/[\w./-]+|\w[\w-]*\.(py|sh|bash|ps1|js|mjs|ts|rb|exe|bat|cmd|pl|php|lua|zsh|fish|psm1|vbs|kts|jar|awk))\b""")

    /** Comando no começo da linha ou de um trecho de código. */
    private val COMMAND = Regex(
        """(?m)(^\s*(\$\s+)?|`(\$\s+)?)(python3?|perl|ruby|php|node|deno|bun|npx|npm|pnpm|yarn|pip3?|uvx?|bash|sh|zsh|pwsh|powershell|curl|wget|docker|git|gh)\s+[\w./@-]+""",
    )

    fun parse(text: String, source: String?): Skill? {
        val clean = text.removePrefix("\uFEFF").replace("\r\n", "\n").trim()
        val lines = clean.lines()
        val end = if (lines.first().trim() == "---") lines.drop(1).indexOfFirst { it.trim() == "---" } else -1
        val header = if (end >= 0) readHeader(lines.subList(1, end + 1)) else emptyMap()
        val body = (if (end >= 0) lines.drop(end + 2) else lines).joinToString("\n").trim()
        if (body.isEmpty()) return null
        val name = header["name"] ?: body.lineSequence().first().trimStart('#', ' ').take(60)
        val id = slug(name).ifEmpty { return null }
        val instructions = if (body.length > MAX_CHARS) {
            SkillTextCondenser.condenseForBudget(body, MAX_CHARS)
        } else {
            body
        }
        return Skill(
            id = id,
            version = header["version"]?.substringBefore('.')?.toIntOrNull()?.coerceAtLeast(1) ?: 1,
            name = name.take(60),
            description = header["description"].orEmpty().take(300),
            group = SkillGroup.Imported,
            origin = SkillOrigin.Imported,
            capability = SkillCapability.GuidesChat,
            instructions = instructions,
            license = header["license"]?.take(120),
            source = source?.take(200),
            language = header["language"]?.take(20),
            blocks = buildList {
                if (TOOL_KEYS.any { !header[it].isNullOrBlank() }) add(SkillBlock.NeedsTools)
                if (SCRIPT.containsMatchIn(body) || COMMAND.containsMatchIn(body)) add(SkillBlock.HasScripts)
            },
            whenToUse = parseHeaderList(header["when-to-use"] ?: header["when_to_use"]),
            whenNotToUse = parseHeaderList(header["when-not-to-use"] ?: header["when_not_to_use"]),
            inputs = parseHeaderList(header["inputs"]),
            outputs = parseHeaderList(header["outputs"]),
            conflictsWith = parseHeaderList(header["conflicts-with"] ?: header["conflicts_with"]),
            userInvocable = parseHeaderBool(header["user-invocable"] ?: header["user_invocable"], default = true),
            modelSelectable = parseHeaderBool(header["model-selectable"] ?: header["model_selectable"], default = true),
            agentPreload = parseHeaderBool(header["agent-preload"] ?: header["agent_preload"], default = false),
            supportedTargets = parseHeaderList(header["supported-targets"] ?: header["targets"]).map { it.lowercase() }.toSet(),
            pathPatterns = parseHeaderList(header["path-patterns"] ?: header["paths"]),
            scope = header["scope"]?.take(80),
        )
    }

    private fun parseHeaderList(raw: String?): List<String> {
        if (raw.isNullOrBlank()) return emptyList()
        return raw.removePrefix("[").removeSuffix("]")
            .split(',', ';')
            .map { it.trim().trimStart('-').trim().trim('"', '\'') }
            .filter { it.isNotEmpty() }
            .distinct()
    }

    private fun parseHeaderBool(raw: String?, default: Boolean): Boolean = when (raw?.trim()?.lowercase()) {
        "true", "yes", "sim", "1" -> true
        "false", "no", "nao", "não", "0" -> false
        else -> default
    }

    private val TOOL_KEYS = listOf("allowed-tools", "tools", "mcp-servers", "hooks")

    /** Só pares simples no primeiro nível. Uma lista recuada conta como conteúdo da chave acima. */
    private fun readHeader(lines: List<String>): Map<String, String> {
        val values = LinkedHashMap<String, String>()
        var last: String? = null
        lines.forEach { line ->
            val key = line.substringBefore(':', "").trim()
            if (line.isNotBlank() && !line.first().isWhitespace() && !line.startsWith("-") && key.isNotEmpty()) {
                val value = line.substringAfter(':').trim().trim('"', '\'')
                values[key.lowercase()] = if (value == ">" || value == "|") "" else value
                last = key.lowercase()
            } else {
                last?.let { values[it] = (values.getValue(it) + " " + line.trim()).trim() }
            }
        }
        return values.filterValues { it.isNotBlank() && it != "[]" }
    }

    private fun slug(name: String): String = Normalizer.normalize(name, Normalizer.Form.NFD)
        .replace(Regex("\\p{Mn}+"), "").lowercase().replace(Regex("[^a-z0-9]+"), "-").trim('-').take(60)
}
