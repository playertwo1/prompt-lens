package io.github.playertwo1.promptlens.swarm

import io.github.playertwo1.promptlens.agent.writeFileAtomically
import io.github.playertwo1.promptlens.core.SwarmPromptDraft
import io.github.playertwo1.promptlens.core.SwarmTarget
import io.github.playertwo1.promptlens.core.SwarmTemplateId
import io.github.playertwo1.promptlens.core.TeamworkPath
import io.github.playertwo1.promptlens.core.WorkerSlice
import io.github.playertwo1.promptlens.core.WorkspaceIsolation
import io.github.playertwo1.promptlens.core.containsSecret
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put
import java.io.File
import java.io.IOException

/**
 * Codifica e decodifica [SwarmPromptDraft] em JSON local sem persistir `contextNotes` (anexos).
 */
object SwarmPromptDraftCodec {
    private val json = Json { ignoreUnknownKeys = true }

    fun encode(draft: SwarmPromptDraft): String {
        val sanitized = draft.withoutContextNotes()
        val obj = buildJsonObject {
            put("version", CURRENT_VERSION)
            put("template", sanitized.template.wireName)
            put("target", sanitized.target.wireName)
            put("goal", sanitized.goal)
            put(
                "slices",
                buildJsonArray {
                    for (slice in sanitized.slices) {
                        add(
                            buildJsonObject {
                                put("name", slice.name)
                                put("owns", slice.owns)
                                put("avoid", slice.avoid)
                                put("dependsOn", slice.dependsOn)
                                put("doneWhen", slice.doneWhen)
                                put("returns", slice.returns)
                            },
                        )
                    }
                },
            )
            put(
                "constraints",
                buildJsonArray {
                    for (item in sanitized.constraints) {
                        add(JsonPrimitive(item))
                    }
                },
            )
            put("verification", sanitized.verification)
            put(
                "workspaceIsolation",
                when (sanitized.workspaceIsolation) {
                    WorkspaceIsolation.Shared -> "shared"
                    WorkspaceIsolation.PerWorkerCopy -> "per_worker_copy"
                },
            )
            put("verifierModel", sanitized.verifierModel)
            put(
                "teamworkPath",
                when (sanitized.teamworkPath) {
                    TeamworkPath.DistributedCoding -> "distributed_coding"
                    TeamworkPath.IterativeCoding -> "iterative_coding"
                    TeamworkPath.DocumentReview -> "document_review"
                    TeamworkPath.MathProof -> "math_proof"
                },
            )
            put("teamworkDone", sanitized.teamworkDone)
            put("teamworkKeep", sanitized.teamworkKeep)
            put("teamworkCheck", sanitized.teamworkCheck)
            put("subagentTarget", sanitized.subagentTarget)
            put("leanMode", sanitized.leanMode)
        }
        return obj.toString()
    }

    fun decode(raw: String): SwarmPromptDraft? {
        val obj = runCatching { json.parseToJsonElement(raw).jsonObject }.getOrNull() ?: return null
        val templateWire = obj.string("template")
        val template = SwarmTemplateId.entries.firstOrNull { it.wireName == templateWire }
            ?: SwarmTemplateId.SwarmParallelImpl
        val target = SwarmTarget.fromWireName(obj.string("target")) ?: SwarmTarget.Antigravity
        val slices = obj["slices"]?.let { element ->
            runCatching {
                element.jsonArray.mapNotNull { item ->
                    runCatching { item.jsonObject }.getOrNull()?.let { sliceObj ->
                        WorkerSlice(
                            name = sliceObj.string("name"),
                            owns = sliceObj.string("owns"),
                            avoid = sliceObj.string("avoid"),
                            dependsOn = sliceObj.string("dependsOn"),
                            doneWhen = sliceObj.string("doneWhen"),
                            returns = sliceObj.string("returns"),
                        )
                    }
                }
            }.getOrNull()
        }.orEmpty()
        val constraints = obj["constraints"]?.let { element ->
            runCatching {
                element.jsonArray.mapNotNull { it.jsonPrimitive.contentOrNull }
            }.getOrNull()
        }.orEmpty()
        val isolation = when (obj.string("workspaceIsolation")) {
            "per_worker_copy" -> WorkspaceIsolation.PerWorkerCopy
            else -> WorkspaceIsolation.Shared
        }
        val teamworkPath = when (obj.string("teamworkPath")) {
            "iterative_coding" -> TeamworkPath.IterativeCoding
            "document_review" -> TeamworkPath.DocumentReview
            "math_proof" -> TeamworkPath.MathProof
            else -> TeamworkPath.DistributedCoding
        }
        return SwarmPromptDraft(
            template = template,
            target = target,
            goal = obj.string("goal"),
            slices = slices,
            constraints = constraints,
            verification = obj.string("verification"),
            workspaceIsolation = isolation,
            verifierModel = obj.string("verifierModel"),
            teamworkPath = teamworkPath,
            teamworkDone = obj.string("teamworkDone"),
            teamworkKeep = obj.string("teamworkKeep"),
            teamworkCheck = obj.string("teamworkCheck"),
            subagentTarget = obj.string("subagentTarget").ifBlank { "research" },
            contextNotes = emptyList(),
            leanMode = obj.bool("leanMode"),
        )
    }

    private fun JsonObject.string(key: String): String = (this[key] as? JsonPrimitive)?.contentOrNull.orEmpty()

    private fun JsonObject.bool(key: String): Boolean = (this[key] as? JsonPrimitive)?.booleanOrNull ?: false

    private const val CURRENT_VERSION = 1
}

/**
 * Guarda apenas o último rascunho não-privado do Criador de Prompts de Enxame em disco local
 * (sem anexos e fora de backups/sync). Chamado fora da main thread.
 */
open class SwarmPromptDraftStore(private val file: File) {
    private val ioLock = Any()

    open fun load(): SwarmPromptDraft? = synchronized(ioLock) {
        if (!file.isFile) return@synchronized null
        try {
            SwarmPromptDraftCodec.decode(file.readText(Charsets.UTF_8))
        } catch (_: IOException) {
            null
        }
    }

    open fun save(draft: SwarmPromptDraft): Boolean = synchronized(ioLock) {
        val sanitized = draft.withoutContextNotes()
        if (sanitized.isEffectivelyEmpty()) {
            clear()
            return@synchronized true
        }
        val encoded = SwarmPromptDraftCodec.encode(sanitized)
        if (containsSecret(encoded)) {
            return@synchronized false
        }
        try {
            writeFileAtomically(file, encoded.toByteArray(Charsets.UTF_8))
            true
        } catch (_: IOException) {
            false
        }
    }

    open fun clear() = synchronized(ioLock) {
        file.delete()
        val parent = file.parentFile ?: return@synchronized
        val legacyTmp = "${file.name}.tmp"
        val uniquePrefix = "${file.name}."
        parent.listFiles { candidate ->
            candidate.name == legacyTmp || (candidate.name.startsWith(uniquePrefix) && candidate.name.endsWith(".tmp"))
        }.orEmpty().forEach { it.delete() }
    }
}
