package io.github.playertwo1.promptlens.core.fixtures

import io.github.playertwo1.promptlens.core.DeliveryMode
import io.github.playertwo1.promptlens.core.QuickFolder
import io.github.playertwo1.promptlens.core.QuickLibrary
import io.github.playertwo1.promptlens.core.QuickPrompt
import io.github.playertwo1.promptlens.core.QuickScope
import io.github.playertwo1.promptlens.core.Rule
import io.github.playertwo1.promptlens.core.Structure
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.boolean
import kotlinx.serialization.json.int
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.long

// Leitura tipada de campos da fixture.
internal fun JsonObject.str(key: String): String = getValue(key).jsonPrimitive.content
internal fun JsonObject.strOrNull(key: String): String? = this[key]?.takeIf { it !is JsonNull }?.jsonPrimitive?.content
internal fun JsonObject.int(key: String): Int = getValue(key).jsonPrimitive.int
internal fun JsonObject.intOrNull(key: String): Int? = this[key]?.takeIf { it !is JsonNull }?.jsonPrimitive?.int
internal fun JsonObject.bool(key: String): Boolean = getValue(key).jsonPrimitive.boolean
internal fun JsonObject.arr(key: String): JsonArray = getValue(key).jsonArray
internal fun JsonObject.obj(key: String): JsonObject = getValue(key).let { it as JsonObject }

// Construção de JSON esperado/produzido.
internal fun jStr(s: String?): JsonElement = if (s == null) JsonNull else JsonPrimitive(s)
internal fun jInt(i: Int?): JsonElement = if (i == null) JsonNull else JsonPrimitive(i)
internal fun jLong(l: Long): JsonElement = JsonPrimitive(l)
internal fun jBool(b: Boolean): JsonElement = JsonPrimitive(b)
internal fun jStrList(l: List<String?>): JsonArray = JsonArray(l.map { jStr(it) })
internal fun jObj(vararg pairs: Pair<String, JsonElement>): JsonObject = JsonObject(mapOf(*pairs))

internal fun structureJson(s: Structure?): JsonElement = if (s == null) {
    JsonNull
} else {
    jObj(
        "id" to jStr(s.id),
        "label" to jStr(s.label),
        "sections" to jStrList(s.sections),
    )
}

internal fun structureFromJson(o: JsonObject): Structure = Structure(o.str("id"), o.str("label"), o.arr("sections").map { it.jsonPrimitive.content })

internal fun ruleFromJson(o: JsonObject): Rule = Rule(
    id = o.str("id"),
    text = o.str("text"),
    scope = o.str("scope"),
    enabled = o.bool("enabled"),
)

internal fun scopeJson(scope: QuickScope): JsonElement = when (scope) {
    is QuickScope.Global -> jObj("kind" to jStr("global"))
    is QuickScope.Project -> jObj("kind" to jStr("project"), "path" to jStr(scope.path))
}

internal fun scopeFromJson(o: JsonObject): QuickScope = when (o.str("kind")) {
    "global" -> QuickScope.Global
    "project" -> QuickScope.Project(o.str("path"))
    else -> throw IllegalArgumentException("scope desconhecido: $o")
}

/** Forma serializada de uma pasta, como o serde do Rust grava (campos camelCase). */
internal fun folderJson(f: QuickFolder): JsonObject = jObj(
    "id" to jStr(f.id),
    "name" to jStr(f.name),
    "icon" to jStr(f.icon),
    "color" to jStr(f.color),
    "scope" to scopeJson(f.scope),
    "collapsed" to jBool(f.collapsed),
    "updatedAt" to jLong(f.updatedAt),
)

internal fun folderFromJson(o: JsonObject): QuickFolder = QuickFolder(
    id = o.str("id"),
    name = o.str("name"),
    icon = o.str("icon"),
    color = o.str("color"),
    scope = scopeFromJson(o.obj("scope")),
    collapsed = o.bool("collapsed"),
    updatedAt = o.getValue("updatedAt").jsonPrimitive.long,
)

/** `trigger` some quando é nulo (`skip_serializing_if`); os demais opcionais saem como null. */
internal fun promptJson(p: QuickPrompt): JsonObject {
    val base = mutableMapOf<String, JsonElement>(
        "id" to jStr(p.id),
        "title" to jStr(p.title),
        "text" to jStr(p.text),
        "folderId" to jStr(p.folderId),
        "icon" to jStr(p.icon),
        "color" to jStr(p.color),
        "scope" to scopeJson(p.scope),
        "pinSlot" to jInt(p.pinSlot),
        "confirm2Clicks" to jBool(p.confirm2Clicks),
        "deliveryMode" to jStr(if (p.deliveryMode == DeliveryMode.SEND) "send" else "insert"),
        "updatedAt" to jLong(p.updatedAt),
    )
    p.trigger?.let { base["trigger"] = jStr(it) }
    return JsonObject(base)
}

internal fun promptFromJson(o: JsonObject): QuickPrompt = QuickPrompt(
    id = o.str("id"),
    title = o.str("title"),
    text = o.str("text"),
    folderId = o.strOrNull("folderId"),
    icon = o.str("icon"),
    color = o.str("color"),
    scope = scopeFromJson(o.obj("scope")),
    pinSlot = o.intOrNull("pinSlot"),
    trigger = o.strOrNull("trigger"),
    confirm2Clicks = o.bool("confirm2Clicks"),
    deliveryMode = if (o.str("deliveryMode") == "send") DeliveryMode.SEND else DeliveryMode.INSERT,
    updatedAt = o.getValue("updatedAt").jsonPrimitive.long,
)

internal fun libraryJson(lib: QuickLibrary): JsonObject = jObj(
    "folders" to JsonArray(lib.folders.map { folderJson(it) }),
    "prompts" to JsonArray(lib.prompts.map { promptJson(it) }),
)

internal fun libraryFromJson(o: JsonObject): QuickLibrary = QuickLibrary(
    folders = o.arr("folders").map { folderFromJson(it.jsonObject) },
    prompts = o.arr("prompts").map { promptFromJson(it.jsonObject) },
)
