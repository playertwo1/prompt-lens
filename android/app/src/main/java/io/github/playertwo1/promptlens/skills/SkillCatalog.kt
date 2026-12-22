package io.github.playertwo1.promptlens.skills

import io.github.playertwo1.promptlens.agent.history.Decoded
import io.github.playertwo1.promptlens.agent.history.long
import io.github.playertwo1.promptlens.agent.history.str
import io.github.playertwo1.promptlens.agent.history.strOrNull
import io.github.playertwo1.promptlens.agent.history.versioned
import io.github.playertwo1.promptlens.library.LibraryFile
import java.io.IOException
import java.text.Normalizer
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

data class SkillCatalogState(
    val imported: List<Skill> = emptyList(),
    val status: SkillCatalogStatus = SkillCatalogStatus.Loading,
) {
    val writable: Boolean
        get() = status == SkillCatalogStatus.Ready || status == SkillCatalogStatus.Recovered ||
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
            is Decoded.Ok -> SkillCatalogState(decoded.value, SkillCatalogStatus.Ready)
            is Decoded.Future -> SkillCatalogState(status = SkillCatalogStatus.NewerVersion)
            Decoded.Invalid -> SkillCatalogState(
                status = if (file.quarantine()) SkillCatalogStatus.Recovered else SkillCatalogStatus.ReadFailed,
            )
        }
    }

    fun find(id: String): Skill? =
        BuiltInSkills.all.firstOrNull { it.id == id } ?: _state.value.imported.firstOrNull { it.id == id }

    /** Skill pronta para uso, ou nulo se saiu do catálogo ou é incompatível. */
    fun usable(ref: SkillRef): Skill? = find(ref.id)?.takeIf { it.compatible }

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
    suspend fun install(preview: SkillPreview): Boolean =
        change { list -> list.filterNot { it.id == preview.skill.id } + preview.skill }

    suspend fun remove(id: String): Boolean = change { list -> list.filterNot { it.id == id } }

    private suspend fun change(transform: (List<Skill>) -> List<Skill>): Boolean = writes.withLock {
        val current = _state.value
        if (!current.writable) return@withLock false
        val next = transform(current.imported)
        val saved = withContext(ioDispatcher) {
            try {
                file.write(SkillFileCodec.encode(next).toString().toByteArray())
                true
            } catch (failed: IOException) {
                false
            }
        }
        _state.value = if (saved) {
            SkillCatalogState(next, SkillCatalogStatus.Ready)
        } else {
            current.copy(status = SkillCatalogStatus.SaveFailed)
        }
        saved
    }

    companion object {
        const val FILE_NAME = "skills.json"
    }
}

internal object SkillFileCodec {
    private const val SCHEMA = 1

    fun encode(skills: List<Skill>): JsonObject = buildJsonObject {
        put("schema", SCHEMA)
        put("skills", buildJsonArray {
            skills.forEach { s ->
                add(buildJsonObject {
                    put("id", s.id)
                    put("version", s.version)
                    put("name", s.name)
                    put("description", s.description)
                    put("instructions", s.instructions)
                    put("license", s.license)
                    put("source", s.source)
                    put("language", s.language)
                    put("blocks", buildJsonArray { s.blocks.forEach { add(it.name) } })
                })
            }
        })
    }

    fun decode(root: JsonObject): Decoded<List<Skill>> = versioned(root, SCHEMA) { obj ->
        (obj.getValue("skills") as JsonArray).map { item ->
            val s = item as JsonObject
            Skill(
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
            )
        }
    }
}

/** Lê um SKILL.md: cabeçalho opcional entre `---` e instruções. Só texto, nada é executado. */
internal object SkillFileParser {
    const val MAX_CHARS = 32_000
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
        return Skill(
            id = id,
            version = header["version"]?.substringBefore('.')?.toIntOrNull()?.coerceAtLeast(1) ?: 1,
            name = name.take(60),
            description = header["description"].orEmpty().take(300),
            group = SkillGroup.Imported,
            origin = SkillOrigin.Imported,
            capability = SkillCapability.GuidesChat,
            instructions = body.take(MAX_CHARS),
            license = header["license"]?.take(120),
            source = source?.take(200),
            language = header["language"]?.take(20),
            blocks = buildList {
                if (TOOL_KEYS.any { !header[it].isNullOrBlank() }) add(SkillBlock.NeedsTools)
                if (SCRIPT.containsMatchIn(body) || COMMAND.containsMatchIn(body)) add(SkillBlock.HasScripts)
                if (body.length > MAX_CHARS) add(SkillBlock.TooLarge)
            },
        )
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
