package io.github.playertwo1.promptlens.library

import io.github.playertwo1.promptlens.core.DeliveryMode
import io.github.playertwo1.promptlens.core.QuickFolder
import io.github.playertwo1.promptlens.core.QuickLibrary
import io.github.playertwo1.promptlens.core.QuickPrompt
import io.github.playertwo1.promptlens.core.QuickPromptRevision
import io.github.playertwo1.promptlens.core.QuickScope
import io.github.playertwo1.promptlens.core.Rule
import io.github.playertwo1.promptlens.core.sanitizeLibrary
import io.github.playertwo1.promptlens.core.sanitizeRules
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import java.io.IOException

/** Versão do esquema do arquivo. Arquivos de versão maior que esta não são sobrescritos. */
const val LIBRARY_SCHEMA_VERSION = 1

/** Arquivo de persistência da biblioteca. O Android usa AtomicFile; os testes usam memória. */
interface LibraryFile {
    /** Bytes atuais, ou null se o arquivo não existe. Lança [IOException] em falha de leitura. */
    fun read(): ByteArray?

    /** Substitui o conteúdo de forma atômica: ou fica o antigo, ou fica o novo. */
    fun write(bytes: ByteArray)

    /** Move o arquivo atual para um nome de quarentena, sem apagar. Devolve true se conseguiu. */
    fun quarantine(): Boolean
}

sealed interface LoadResult {
    data class Loaded(val quick: QuickLibrary, val rules: List<Rule>) : LoadResult
    data object Missing : LoadResult
    data class Corrupt(val quarantined: Boolean) : LoadResult
    data class FutureVersion(val version: Int) : LoadResult
    data object ReadFailed : LoadResult
}

/** Lê e grava a biblioteca. Não guarda rascunho nem resultado: só prompts rápidos e regras. */
class LibraryStore(private val file: LibraryFile) {
    fun load(): LoadResult {
        val bytes: ByteArray = try {
            file.read()
        } catch (failed: IOException) {
            return LoadResult.ReadFailed
        } ?: return LoadResult.Missing
        return when (val decoded = LibraryCodec.decode(bytes)) {
            is LibraryCodec.Decoded.Ok -> LoadResult.Loaded(decoded.quick, decoded.rules)
            is LibraryCodec.Decoded.Future -> LoadResult.FutureVersion(decoded.version)
            LibraryCodec.Decoded.Invalid -> LoadResult.Corrupt(quarantined = file.quarantine())
        }
    }

    /** Grava o estado. False se a escrita falhar; o arquivo anterior continua válido. */
    fun save(quick: QuickLibrary, rules: List<Rule>): Boolean = try {
        file.write(LibraryCodec.encode(quick, rules))
        true
    } catch (failed: IOException) {
        false
    }
}

/** Formato JSON versionado. Campos desconhecidos são ignorados; campos faltando ou de tipo errado invalidam. */
internal object LibraryCodec {
    sealed interface Decoded {
        data class Ok(val quick: QuickLibrary, val rules: List<Rule>) : Decoded
        data class Future(val version: Int) : Decoded
        data object Invalid : Decoded
    }

    fun encode(quick: QuickLibrary, rules: List<Rule>): ByteArray {
        val root = buildJsonObject {
            put("schema", LIBRARY_SCHEMA_VERSION)
            put(
                "quick",
                buildJsonObject {
                    put("folders", buildJsonArray { quick.folders.forEach { add(folderJson(it)) } })
                    put("prompts", buildJsonArray { quick.prompts.forEach { add(promptJson(it)) } })
                },
            )
            put("rules", buildJsonArray { rules.forEach { add(ruleJson(it)) } })
        }
        return root.toString().toByteArray(Charsets.UTF_8)
    }

    fun decode(bytes: ByteArray): Decoded {
        val root = try {
            Json.parseToJsonElement(String(bytes, Charsets.UTF_8)) as? JsonObject ?: return Decoded.Invalid
        } catch (invalid: Exception) {
            return Decoded.Invalid
        }
        val schema = (root["schema"] as? JsonPrimitive)?.takeIf { !it.isString }?.content?.toIntOrNull()
            ?: return Decoded.Invalid
        if (schema > LIBRARY_SCHEMA_VERSION) return Decoded.Future(schema)
        if (schema < 1) return Decoded.Invalid
        return try {
            val quick = root.obj("quick")
            val library = sanitizeLibrary(
                QuickLibrary(
                    folders = quick.array("folders").map { folderFrom(it.asObject()) },
                    prompts = quick.array("prompts").map { promptFrom(it.asObject()) },
                ),
            )
            val rules = sanitizeRules(root.array("rules").map { ruleFrom(it.asObject()) })
            Decoded.Ok(library, rules)
        } catch (invalid: Exception) {
            Decoded.Invalid
        }
    }

    private fun folderJson(f: QuickFolder): JsonObject = buildJsonObject {
        put("id", f.id)
        put("name", f.name)
        put("icon", f.icon)
        put("color", f.color)
        put("scope", scopeJson(f.scope))
        put("collapsed", f.collapsed)
        put("updatedAt", f.updatedAt)
    }

    private fun promptJson(p: QuickPrompt): JsonObject = buildJsonObject {
        put("id", p.id)
        put("title", p.title)
        put("text", p.text)
        put("folderId", p.folderId)
        put("icon", p.icon)
        put("color", p.color)
        put("scope", scopeJson(p.scope))
        put("pinSlot", p.pinSlot)
        put("trigger", p.trigger)
        put("confirm2Clicks", p.confirm2Clicks)
        put("deliveryMode", p.deliveryMode.name)
        put("updatedAt", p.updatedAt)
        if (p.revisions.isNotEmpty()) {
            put("revisions", buildJsonArray { p.revisions.forEach { add(revisionJson(it)) } })
        }
    }

    private fun revisionJson(r: QuickPromptRevision): JsonObject = buildJsonObject {
        put("savedAt", r.savedAt)
        put("title", r.title)
        put("text", r.text)
    }

    private fun ruleJson(r: Rule): JsonObject = buildJsonObject {
        put("id", r.id)
        put("text", r.text)
        put("scope", r.scope)
        put("enabled", r.enabled)
    }

    private fun scopeJson(scope: QuickScope): JsonObject = when (scope) {
        is QuickScope.Global -> buildJsonObject { put("kind", "global") }
        is QuickScope.Project -> buildJsonObject {
            put("kind", "project")
            put("path", scope.path)
        }
    }

    private fun scopeFrom(obj: JsonObject): QuickScope = when (obj.str("kind")) {
        "global" -> QuickScope.Global
        "project" -> QuickScope.project(obj.str("path"))
        else -> throw IllegalArgumentException("escopo desconhecido")
    }

    private fun folderFrom(o: JsonObject) = QuickFolder(
        id = o.str("id"),
        name = o.str("name"),
        icon = o.str("icon"),
        color = o.str("color"),
        scope = scopeFrom(o.obj("scope")),
        collapsed = o.bool("collapsed"),
        updatedAt = o.long("updatedAt"),
    )

    private fun promptFrom(o: JsonObject): QuickPrompt {
        val revisions = when (val raw = o["revisions"]) {
            null, is JsonNull -> emptyList()
            is JsonArray -> raw.map { revisionFrom(it.asObject()) }
            else -> throw IllegalArgumentException("campo revisions não é lista")
        }
        return QuickPrompt(
            id = o.str("id"),
            title = o.str("title"),
            text = o.str("text"),
            folderId = o.strOrNull("folderId"),
            icon = o.str("icon"),
            color = o.str("color"),
            scope = scopeFrom(o.obj("scope")),
            pinSlot = o["pinSlot"]?.takeIf { it !is JsonNull }?.let { (it as JsonPrimitive).content.toInt() },
            trigger = o.strOrNull("trigger"),
            confirm2Clicks = o.bool("confirm2Clicks"),
            deliveryMode = DeliveryMode.valueOf(o.str("deliveryMode")),
            updatedAt = o.long("updatedAt"),
            revisions = revisions,
        )
    }

    private fun revisionFrom(o: JsonObject) = QuickPromptRevision(
        savedAt = o.long("savedAt"),
        title = o.str("title"),
        text = o.str("text"),
    )

    private fun ruleFrom(o: JsonObject) = Rule(
        id = o.str("id"),
        text = o.str("text"),
        scope = o.str("scope"),
        enabled = o.bool("enabled"),
    )

    private fun kotlinx.serialization.json.JsonElement.asObject(): JsonObject = this as JsonObject

    private fun JsonObject.obj(key: String): JsonObject = getValue(key) as JsonObject

    private fun JsonObject.array(key: String): JsonArray = getValue(key) as JsonArray

    private fun JsonObject.str(key: String): String {
        val value = getValue(key) as JsonPrimitive
        require(value.isString) { "campo $key não é texto" }
        return value.content
    }

    private fun JsonObject.strOrNull(key: String): String? = this[key]?.takeIf { it !is JsonNull }?.let { (it as JsonPrimitive).content }

    private fun JsonObject.bool(key: String): Boolean {
        val value = getValue(key) as JsonPrimitive
        require(!value.isString) { "campo $key não é booleano" }
        return value.content.toBooleanStrict()
    }

    private fun JsonObject.long(key: String): Long {
        val value = getValue(key) as JsonPrimitive
        require(!value.isString) { "campo $key não é número" }
        return value.content.toLong()
    }
}
