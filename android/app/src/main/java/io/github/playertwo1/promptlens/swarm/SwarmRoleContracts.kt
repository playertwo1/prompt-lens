package io.github.playertwo1.promptlens.swarm

import io.github.playertwo1.promptlens.core.SwarmTarget
import io.github.playertwo1.promptlens.core.WorkerSlice
import io.github.playertwo1.promptlens.skills.Skill
import io.github.playertwo1.promptlens.skills.SkillRef
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put

/**
 * Nomes internos do piloto S17 (`esclarecer`, `planejar`, `revisar`).
 * Eles NÃO equivalem automaticamente a IDs do catálogo de Skills.
 */
val INTERNAL_ROLE_NAMES: Set<String> = setOf("esclarecer", "planejar", "revisar")

/** Indica se [name] é um nome interno de etapa/papel e não um ID garantido do catálogo. */
fun isInternalRoleName(name: String): Boolean = name.trim().lowercase() in INTERNAL_ROLE_NAMES

private val INTERNAL_ROLE_CATALOG_MAP: Map<String, SkillRef> = emptyMap()

/**
 * Nomes internos (`esclarecer`, `planejar`, `revisar`) nunca resolvem automaticamente para uma
 * [SkillRef] do catálogo: o vínculo precisa ser informado explicitamente no contrato.
 */
fun resolveCatalogSkillRefForInternalName(internalName: String): SkillRef? = INTERNAL_ROLE_CATALOG_MAP[internalName.trim().lowercase()]

/** Modo de uso de um contrato por papel/etapa (distingue renderização local de geração dinâmica). */
enum class RoleContractMode(val wireName: String) {
    LocalRender("local_render"),
    DynamicEnhance("dynamic_enhance"),
    ManualPaste("manual_paste"),
    ;

    companion object {
        fun fromWire(value: String?): RoleContractMode = entries.firstOrNull { it.wireName == value } ?: LocalRender
    }
}

/** Estado de suporte de delegação do destino. */
enum class TargetSupportStatus(val label: String) {
    Supported("suportado"),
    Experimental("experimental"),
    Unavailable("indisponível"),
    Unknown("desconhecido"),
}

/** Evidência declarada de suporte de delegação para um destino externo. */
data class TargetDelegationCapability(
    val status: TargetSupportStatus,
    val supportsDelegation: Boolean,
    val note: String,
    val unavailabilityText: String? = null,
)

/** Contrato estruturado de papel/etapa para composição C4 (extensão retrocompatível de [WorkerSlice]). */
data class RoleContract(
    val roleId: String,
    val title: String = "",
    val skillRef: SkillRef? = null,
    val mode: RoleContractMode = RoleContractMode.LocalRender,
    val producer: String = roleId,
    val consumer: String = "usuario",
    val requiredFields: List<String> = emptyList(),
    val inputs: Map<String, String> = emptyMap(),
    val outputs: Map<String, RoutineValueType> = emptyMap(),
    val acceptanceProof: String = "",
    val stopCondition: String = "",
    val writePaths: List<String> = emptyList(),
    val dependsOn: List<String> = emptyList(),
) {
    /** Converte para [WorkerSlice] preservando compatibilidade com fluxos e rascunhos legados. */
    fun toWorkerSlice(): WorkerSlice = WorkerSlice(
        name = title.ifBlank { roleId },
        owns = writePaths.joinToString(", ").ifBlank { roleId },
        avoid = "",
        dependsOn = dependsOn.joinToString(", "),
        doneWhen = acceptanceProof,
        returns = outputs.keys.joinToString(", "),
    )

    companion object {
        /** Lê um [WorkerSlice] legado como [RoleContract] sem exigir campos novos. */
        fun fromLegacySlice(slice: WorkerSlice, fallbackId: String): RoleContract {
            val id = slice.name.trim().ifBlank { fallbackId }
            val deps = slice.dependsOn.split(",", ";")
                .map { it.trim() }
                .filter { it.isNotEmpty() }
            val paths = slice.owns.split(",", ";")
                .map { it.trim() }
                .filter { it.isNotEmpty() }
            val outputs = slice.returns.split(",", ";")
                .map { it.trim() }
                .filter { it.isNotEmpty() }
                .associateWith { RoutineValueType.Texto }
            return RoleContract(
                roleId = id,
                title = slice.name.trim(),
                skillRef = null,
                mode = RoleContractMode.LocalRender,
                producer = id,
                consumer = "usuario",
                requiredFields = emptyList(),
                inputs = emptyMap(),
                outputs = outputs,
                acceptanceProof = slice.doneWhen.trim(),
                stopCondition = "",
                writePaths = paths,
                dependsOn = deps,
            )
        }
    }
}

/** Problemas estruturais ou de compatibilidade detectados antes de copiar o prompt. */
sealed interface RoleContractIssue {
    val summary: String

    data class EmptyRoleId(val index: Int) : RoleContractIssue {
        override val summary: String = "Etapa na posição ${index + 1} está sem identificador de papel."
    }

    data class DuplicateRoleId(val roleId: String) : RoleContractIssue {
        override val summary: String = "Papel duplicado: `$roleId`."
    }

    data class MissingRequiredInput(
        val roleId: String,
        val field: String,
        val reference: String?,
    ) : RoleContractIssue {
        override val summary: String = if (reference.isNullOrBlank()) {
            "Falta entrada obrigatória `$field` no papel `$roleId`."
        } else {
            "Entrada obrigatória `$field` do papel `$roleId` aponta para referência ausente: `$reference`."
        }
    }

    data class OrderInversion(
        val roleId: String,
        val producerId: String,
        val detail: String,
    ) : RoleContractIssue {
        override val summary: String = "Ordem invertida entre `$producerId` e `$roleId`: $detail"
    }

    data class Cycle(val chain: List<String>) : RoleContractIssue {
        override val summary: String = "Ciclo detectado entre papéis: ${chain.joinToString(" -> ")}."
    }

    data class WriteConflict(
        val firstRoleId: String,
        val secondRoleId: String,
        val path: String,
    ) : RoleContractIssue {
        override val summary: String = "Conflito de escrita entre `$firstRoleId` e `$secondRoleId` no caminho `$path`."
    }

    data class SkillNotFound(
        val roleId: String,
        val skillId: String,
    ) : RoleContractIssue {
        override val summary: String = "Skill `$skillId` vinculada ao papel `$roleId` não existe no catálogo atual."
    }

    data class SkillVersionMismatch(
        val roleId: String,
        val skillId: String,
        val expectedVersion: Int,
        val actualVersion: Int,
    ) : RoleContractIssue {
        override val summary: String =
            "Versão divergente da skill `$skillId` no papel `$roleId` (esperada v$expectedVersion, catálogo v$actualVersion)."
    }

    data class SkillDigestMismatch(
        val roleId: String,
        val skillId: String,
        val expectedDigest: String,
        val actualDigest: String,
    ) : RoleContractIssue {
        override val summary: String =
            "Digest divergente da skill `$skillId` no papel `$roleId` (esperado `$expectedDigest`, catálogo `$actualDigest`)."
    }

    data class TargetDelegationUnavailable(
        val target: SwarmTarget,
        val reason: String,
        val singleAgentAllowed: Boolean,
    ) : RoleContractIssue {
        override val summary: String = if (singleAgentAllowed) {
            "Destino `${target.wireName}` não suporta delegação: $reason. Fluxo individual sequencial permitido como alternativa."
        } else {
            "Destino `${target.wireName}` não suporta delegação: $reason. Fluxo individual não permitido para este contrato."
        }
    }
}

/** Resultado completo da validação local de contratos por papel (C4.2). */
data class RoleContractValidationResult(
    val orderedRoles: List<RoleContract>,
    val issues: List<RoleContractIssue>,
    val warnings: List<String>,
    val targetCapability: TargetDelegationCapability,
    val canCopyAsMultiAgent: Boolean,
    val canFallbackToSingleAgent: Boolean,
) {
    val isValid: Boolean get() = issues.isEmpty()
}

/** Prévia renderizada localmente (nunca inicia agentes nem chama [SwarmEngine]). */
data class RoleContractPreview(
    val target: SwarmTarget,
    val renderMode: RoleContractMode,
    val targetSupport: TargetSupportStatus,
    val unavailabilityText: String?,
    val estimatedCalls: Int,
    val estimatedCostLabel: String,
    val validation: RoleContractValidationResult,
    val markdown: String,
) {
    /** A prévia nunca fiscaliza a execução do destino externo. */
    val enforcesExternalTarget: Boolean get() = false

    /** O criador entrega apenas texto; nunca inicia agentes. */
    val startsAgents: Boolean get() = false
}

/** Piloto canônico C4.3: `esclarecer -> planejar -> revisar` (sem auto-vínculo a IDs do catálogo). */
fun pilotRoleContracts(
    esclarecerSkill: SkillRef? = null,
    planejarSkill: SkillRef? = null,
    revisarSkill: SkillRef? = null,
): List<RoleContract> = listOf(
    RoleContract(
        roleId = "esclarecer",
        title = "Esclarecer",
        skillRef = esclarecerSkill,
        mode = RoleContractMode.LocalRender,
        producer = "esclarecer",
        consumer = "planejar",
        requiredFields = listOf("pedido"),
        inputs = linkedMapOf("pedido" to "input.pedido"),
        outputs = linkedMapOf(
            "escopo" to RoutineValueType.Texto,
            "criterios" to RoutineValueType.Lista,
        ),
        acceptanceProof = "Escopo objetivo e critérios verificáveis preenchidos.",
        stopCondition = "Interromper se o pedido estiver vazio ou contraditório.",
        writePaths = emptyList(),
        dependsOn = emptyList(),
    ),
    RoleContract(
        roleId = "planejar",
        title = "Planejar",
        skillRef = planejarSkill,
        mode = RoleContractMode.LocalRender,
        producer = "planejar",
        consumer = "revisar",
        requiredFields = listOf("escopo"),
        inputs = linkedMapOf(
            "escopo" to "esclarecer.escopo",
            "criterios" to "esclarecer.criterios",
        ),
        outputs = linkedMapOf(
            "plano" to RoutineValueType.Texto,
            "etapas" to RoutineValueType.Lista,
        ),
        acceptanceProof = "Plano executável derivado do escopo e critérios.",
        stopCondition = "Não iniciar sem `escopo` produzido por `esclarecer`.",
        writePaths = emptyList(),
        dependsOn = listOf("esclarecer"),
    ),
    RoleContract(
        roleId = "revisar",
        title = "Revisar",
        skillRef = revisarSkill,
        mode = RoleContractMode.LocalRender,
        producer = "revisar",
        consumer = "usuario",
        requiredFields = listOf("escopo", "plano"),
        inputs = linkedMapOf(
            "escopo" to "esclarecer.escopo",
            "plano" to "planejar.plano",
        ),
        outputs = linkedMapOf(
            "parecer" to RoutineValueType.Veredito,
            "pendencias" to RoutineValueType.Lista,
        ),
        acceptanceProof = "Parecer explícito (`approve`, `reject`, `tie` ou `needs_input`) com pendências.",
        stopCondition = "Reprovar se faltar `escopo` ou `plano`, ou se houver lacuna bloqueante.",
        writePaths = emptyList(),
        dependsOn = listOf("planejar"),
    ),
)

/** Capacidade padrão de delegação conhecida por destino (C4.5). */
fun defaultTargetCapability(target: SwarmTarget): TargetDelegationCapability = when (target) {
    SwarmTarget.Antigravity -> TargetDelegationCapability(
        status = TargetSupportStatus.Supported,
        supportsDelegation = true,
        note = "Coordenação via comandos de enxame do Antigravity (suporte declarado localmente).",
    )
    SwarmTarget.CodexSubagents -> TargetDelegationCapability(
        status = TargetSupportStatus.Supported,
        supportsDelegation = true,
        note = "Subagentes via `spawn_agent` e `wait` no OpenAI Codex CLI.",
    )
    SwarmTarget.ClaudeSubagents -> TargetDelegationCapability(
        status = TargetSupportStatus.Supported,
        supportsDelegation = true,
        note = "Subagentes isolados via ferramenta `Agent` no Claude Code.",
    )
    SwarmTarget.ClaudeAgentTeams -> TargetDelegationCapability(
        status = TargetSupportStatus.Experimental,
        supportsDelegation = true,
        note = "Claude Code Agent Teams [Experimental]; exige habilitação no ambiente de destino.",
    )
}

/** Validador local de contratos por papel (C4.2). */
object RoleContractValidator {
    private data class IndexedContracts(
        val byId: LinkedHashMap<String, RoleContract>,
        val indexById: HashMap<String, Int>,
    )

    fun validate(
        contracts: List<RoleContract>,
        target: SwarmTarget = SwarmTarget.Antigravity,
        catalog: List<Skill> = emptyList(),
        targetCapability: TargetDelegationCapability = defaultTargetCapability(target),
        allowSingleAgentFallback: Boolean = false,
        rootInputs: Set<String> = setOf("pedido"),
    ): RoleContractValidationResult {
        val issues = mutableListOf<RoleContractIssue>()
        val warnings = mutableListOf<String>()
        val indexed = indexContracts(contracts, issues, warnings)

        validateSkillRefs(indexed.byId.values, catalog, issues, warnings)
        val depsByRole = buildDependenciesAndValidate(indexed, rootInputs, issues)
        val order = topologicalOrderAndDetectCycles(indexed.byId.keys, depsByRole, issues)
        validateWriteConflicts(indexed.byId.values.toList(), issues)
        validateTargetDelegation(target, targetCapability, allowSingleAgentFallback, issues)

        val ordered = order.mapNotNull { indexed.byId[it] }
        val nonDelegationIssues = issues.filterNot { it is RoleContractIssue.TargetDelegationUnavailable }
        return RoleContractValidationResult(
            orderedRoles = ordered,
            issues = issues.distinctBy { it.summary },
            warnings = warnings.distinct(),
            targetCapability = targetCapability,
            canCopyAsMultiAgent = issues.isEmpty(),
            canFallbackToSingleAgent = !targetCapability.supportsDelegation &&
                allowSingleAgentFallback &&
                nonDelegationIssues.isEmpty(),
        )
    }

    private fun indexContracts(
        contracts: List<RoleContract>,
        issues: MutableList<RoleContractIssue>,
        warnings: MutableList<String>,
    ): IndexedContracts {
        val byId = LinkedHashMap<String, RoleContract>()
        val indexById = HashMap<String, Int>()
        contracts.forEachIndexed { idx, contract ->
            val id = contract.roleId.trim()
            when {
                id.isEmpty() -> issues += RoleContractIssue.EmptyRoleId(idx)
                byId.containsKey(id) -> issues += RoleContractIssue.DuplicateRoleId(id)
                else -> {
                    byId[id] = contract
                    indexById[id] = idx
                }
            }
            if (contract.skillRef == null && isInternalRoleName(id)) {
                warnings += "O nome interno `$id` não equivale automaticamente a um ID do catálogo de Skills."
            }
        }
        return IndexedContracts(byId = byId, indexById = indexById)
    }

    private fun validateSkillRefs(
        contracts: Collection<RoleContract>,
        catalog: List<Skill>,
        issues: MutableList<RoleContractIssue>,
        warnings: MutableList<String>,
    ) {
        if (catalog.isEmpty()) {
            contracts.forEach { contract ->
                if (contract.skillRef != null) {
                    warnings += "Catálogo não fornecido para validar `SkillRef` `${contract.skillRef.id}` em `${contract.roleId}`."
                }
            }
            return
        }
        val catalogById = catalog.associateBy { it.id }
        contracts.forEach { contract -> validateSingleSkillRef(contract, catalogById, issues) }
    }

    private fun validateSingleSkillRef(
        contract: RoleContract,
        catalogById: Map<String, Skill>,
        issues: MutableList<RoleContractIssue>,
    ) {
        val ref = contract.skillRef ?: return
        val skill = catalogById[ref.id]
        if (skill == null) {
            issues += RoleContractIssue.SkillNotFound(contract.roleId, ref.id)
            return
        }
        if (skill.version != ref.version) {
            issues += RoleContractIssue.SkillVersionMismatch(
                roleId = contract.roleId,
                skillId = ref.id,
                expectedVersion = ref.version,
                actualVersion = skill.version,
            )
        }
        val expectedDigest = ref.digest
        if (!expectedDigest.isNullOrBlank() && skill.digest != expectedDigest) {
            issues += RoleContractIssue.SkillDigestMismatch(
                roleId = contract.roleId,
                skillId = ref.id,
                expectedDigest = expectedDigest,
                actualDigest = skill.digest,
            )
        }
    }

    private fun buildDependenciesAndValidate(
        indexed: IndexedContracts,
        rootInputs: Set<String>,
        issues: MutableList<RoleContractIssue>,
    ): LinkedHashMap<String, LinkedHashSet<String>> {
        val depsByRole = LinkedHashMap<String, LinkedHashSet<String>>()
        for ((roleId, contract) in indexed.byId) {
            val deps = LinkedHashSet<String>()
            collectExplicitDependencies(roleId, contract, indexed, deps, issues)
            collectInputDependencies(roleId, contract, indexed, rootInputs, deps, issues)
            validateRequiredFields(roleId, contract, issues)
            depsByRole[roleId] = deps
        }
        return depsByRole
    }

    private fun collectExplicitDependencies(
        roleId: String,
        contract: RoleContract,
        indexed: IndexedContracts,
        deps: MutableSet<String>,
        issues: MutableList<RoleContractIssue>,
    ) {
        val roleIdx = indexed.indexById.getValue(roleId)
        for (dep in contract.dependsOn) {
            val cleanDep = dep.trim()
            if (cleanDep.isEmpty()) continue
            if (cleanDep == roleId) {
                issues += RoleContractIssue.Cycle(listOf(roleId, roleId))
            } else if (cleanDep in indexed.byId) {
                deps += cleanDep
                if (indexed.indexById.getValue(cleanDep) > roleIdx) {
                    issues += RoleContractIssue.OrderInversion(
                        roleId = roleId,
                        producerId = cleanDep,
                        detail = "`$roleId` aparece antes do produtor `$cleanDep` na sequência declarada.",
                    )
                }
            }
        }
    }

    private data class InputRef(
        val roleId: String,
        val field: String,
        val ref: String,
        val owner: String,
        val sourceField: String,
    )

    private fun collectInputDependencies(
        roleId: String,
        contract: RoleContract,
        indexed: IndexedContracts,
        rootInputs: Set<String>,
        deps: MutableSet<String>,
        issues: MutableList<RoleContractIssue>,
    ) {
        for ((field, ref) in contract.inputs) {
            val dot = ref.indexOf('.')
            if (dot <= 0 || dot == ref.lastIndex) {
                issues += RoleContractIssue.MissingRequiredInput(roleId, field, ref)
                continue
            }
            val owner = ref.substring(0, dot).trim()
            val sourceField = ref.substring(dot + 1).trim()
            if (owner == "input") {
                if (sourceField !in rootInputs) {
                    issues += RoleContractIssue.MissingRequiredInput(roleId, field, ref)
                }
            } else {
                val inputRef = InputRef(roleId, field, ref, owner, sourceField)
                resolveProducerInput(inputRef, contract, indexed, deps, issues)
            }
        }
    }

    private fun resolveProducerInput(
        input: InputRef,
        contract: RoleContract,
        indexed: IndexedContracts,
        deps: MutableSet<String>,
        issues: MutableList<RoleContractIssue>,
    ) {
        val producer = indexed.byId[input.owner]
        val roleIdx = indexed.indexById.getValue(input.roleId)
        when {
            producer == null || input.sourceField !in producer.outputs ->
                issues += RoleContractIssue.MissingRequiredInput(input.roleId, input.field, input.ref)
            input.owner == input.roleId ->
                issues += RoleContractIssue.Cycle(listOf(input.roleId, input.roleId))
            else -> {
                deps += input.owner
                if (indexed.indexById.getValue(input.owner) > roleIdx && contract.dependsOn.none { it.trim() == input.owner }) {
                    issues += RoleContractIssue.OrderInversion(
                        roleId = input.roleId,
                        producerId = input.owner,
                        detail = "consome `${input.ref}`, mas aparece antes do produtor `${input.owner}`.",
                    )
                }
            }
        }
    }

    private fun validateRequiredFields(
        roleId: String,
        contract: RoleContract,
        issues: MutableList<RoleContractIssue>,
    ) {
        for (req in contract.requiredFields) {
            val cleanReq = req.trim()
            if (cleanReq.isNotEmpty() && contract.inputs[cleanReq].isNullOrBlank()) {
                issues += RoleContractIssue.MissingRequiredInput(roleId, cleanReq, null)
            }
        }
    }

    private fun topologicalOrderAndDetectCycles(
        ids: Set<String>,
        depsByRole: Map<String, Set<String>>,
        issues: MutableList<RoleContractIssue>,
    ): List<String> {
        val order = mutableListOf<String>()
        val state = HashMap<String, Int>()
        val stack = mutableListOf<String>()
        val reportedCycles = HashSet<Set<String>>()

        fun recordCycle(dep: String) {
            val start = stack.indexOf(dep)
            if (start < 0) return
            val cycle = stack.subList(start, stack.size) + dep
            if (reportedCycles.add(cycle.toSet())) {
                issues += RoleContractIssue.Cycle(cycle)
            }
        }

        fun dfs(id: String) {
            state[id] = 1
            stack += id
            for (dep in depsByRole[id].orEmpty()) {
                when (state[dep] ?: 0) {
                    1 -> recordCycle(dep)
                    0 -> dfs(dep)
                }
            }
            stack.removeAt(stack.lastIndex)
            state[id] = 2
            order += id
        }

        for (id in ids) {
            if ((state[id] ?: 0) == 0) dfs(id)
        }
        return order
    }

    private fun validateWriteConflicts(
        roleList: List<RoleContract>,
        issues: MutableList<RoleContractIssue>,
    ) {
        for (i in roleList.indices) {
            val a = roleList[i]
            val pathsA = a.writePaths.mapNotNull(::normalizeWritePath)
            if (pathsA.isEmpty()) continue
            for (j in i + 1 until roleList.size) {
                val b = roleList[j]
                val pathsB = b.writePaths.mapNotNull(::normalizeWritePath)
                val conflictPath = findFirstOverlappingPath(pathsA, pathsB) ?: continue
                issues += RoleContractIssue.WriteConflict(
                    firstRoleId = a.roleId,
                    secondRoleId = b.roleId,
                    path = conflictPath,
                )
            }
        }
    }

    private fun findFirstOverlappingPath(pathsA: List<String>, pathsB: List<String>): String? {
        for (pa in pathsA) {
            val overlap = pathsB.firstOrNull { pb -> pathsOverlap(pa, pb) }
            if (overlap != null) {
                return if (pa.length <= overlap.length) pa else overlap
            }
        }
        return null
    }

    private fun validateTargetDelegation(
        target: SwarmTarget,
        targetCapability: TargetDelegationCapability,
        allowSingleAgentFallback: Boolean,
        issues: MutableList<RoleContractIssue>,
    ) {
        if (targetCapability.supportsDelegation) return
        val reason = targetCapability.unavailabilityText
            ?.takeIf { it.isNotBlank() }
            ?: targetCapability.note.ifBlank { "delegação indisponível neste destino" }
        issues += RoleContractIssue.TargetDelegationUnavailable(
            target = target,
            reason = reason,
            singleAgentAllowed = allowSingleAgentFallback,
        )
    }

    private fun normalizeWritePath(raw: String): String? {
        val norm = raw.trim().replace('\\', '/').trimStart('/').trimEnd('/')
        return norm.takeIf { it.isNotEmpty() }
    }

    private fun pathsOverlap(a: String, b: String): Boolean {
        val la = a.lowercase()
        val lb = b.lowercase()
        val prefixA = la.substringBefore("/**").substringBefore("/*").trimEnd('/')
        val prefixB = lb.substringBefore("/**").substringBefore("/*").trimEnd('/')
        val prefixesOverlap = prefixA.isNotEmpty() &&
            prefixB.isNotEmpty() &&
            (
                prefixA == prefixB ||
                    (la.contains('*') && lb.startsWith("$prefixA/")) ||
                    (lb.contains('*') && la.startsWith("$prefixB/"))
                )
        return la == lb || prefixesOverlap
    }
}

/** Renderizador local puro de contratos por papel (C4.5). Nunca inicia agentes. */
object RoleContractRenderer {
    const val NO_ENFORCEMENT_DISCLAIMER =
        "Esta prévia é apenas texto; o PromptLens não fiscaliza nem garante a execução no destino externo."
    const val NO_ASSUMED_SUCCESS_RULE =
        "Nenhuma etapa dependente pode presumir sucesso da etapa anterior sem receber os campos obrigatórios e a prova de aceite."

    fun render(
        goal: String,
        contracts: List<RoleContract>,
        target: SwarmTarget = SwarmTarget.Antigravity,
        renderMode: RoleContractMode = RoleContractMode.LocalRender,
        catalog: List<Skill> = emptyList(),
        targetCapability: TargetDelegationCapability = defaultTargetCapability(target),
        allowSingleAgentFallback: Boolean = false,
        rootInputs: Set<String> = setOf("pedido"),
    ): RoleContractPreview {
        val validation = RoleContractValidator.validate(
            contracts = contracts,
            target = target,
            catalog = catalog,
            targetCapability = targetCapability,
            allowSingleAgentFallback = allowSingleAgentFallback,
            rootInputs = rootInputs,
        )
        val calls = validation.orderedRoles.size.coerceAtLeast(contracts.size)
        val costLabel = estimatedCostLabel(renderMode, calls)
        val unavailability = resolveUnavailability(target, targetCapability)

        val markdown = buildString {
            val leadCommand = if (target == SwarmTarget.Antigravity && targetCapability.supportsDelegation) {
                "/teamwork "
            } else {
                ""
            }
            appendLine("$leadCommand${goal.trim().ifBlank { "[Descreva o objetivo]" }}")
            appendLine()
            appendModeAndTarget(renderMode, target, targetCapability, costLabel, unavailability)
            appendHandoffRules()
            if (!targetCapability.supportsDelegation) {
                appendDelegationImpediment(unavailability, allowSingleAgentFallback)
            }
            appendLine("## Papéis e contratos")
            validation.orderedRoles.ifEmpty { contracts }.forEach { appendRoleContract(it) }
            appendOpenPoints(validation)
        }.trim()

        return RoleContractPreview(
            target = target,
            renderMode = renderMode,
            targetSupport = targetCapability.status,
            unavailabilityText = unavailability,
            estimatedCalls = calls,
            estimatedCostLabel = costLabel,
            validation = validation,
            markdown = markdown,
        )
    }

    private fun estimatedCostLabel(renderMode: RoleContractMode, calls: Int): String = when (renderMode) {
        RoleContractMode.LocalRender -> "Renderização local: 0 chamadas agora (custo estimado no destino: $calls etapas)"
        RoleContractMode.DynamicEnhance -> "Geração dinâmica: 1 chamada para compor + custo estimado de $calls etapas no destino"
        RoleContractMode.ManualPaste -> "Cópia manual: 0 chamadas agora (custo estimado no destino: $calls etapas)"
    }

    private fun resolveUnavailability(
        target: SwarmTarget,
        targetCapability: TargetDelegationCapability,
    ): String? = if (targetCapability.supportsDelegation) {
        targetCapability.unavailabilityText
    } else {
        targetCapability.unavailabilityText
            ?: "Delegação indisponível em `${target.wireName}`: ${targetCapability.note}"
    }

    private fun StringBuilder.appendModeAndTarget(
        renderMode: RoleContractMode,
        target: SwarmTarget,
        targetCapability: TargetDelegationCapability,
        costLabel: String,
        unavailability: String?,
    ) {
        appendLine("## Modo e destino")
        appendLine("- Modo: ${renderModeLabel(renderMode)}")
        appendLine("- Destino: ${target.wireName} (suporte: ${targetCapability.status.label})")
        appendLine("- Custo estimado: $costLabel")
        if (!unavailability.isNullOrBlank()) {
            appendLine("- Indisponibilidade: $unavailability")
        }
        appendLine()
    }

    private fun StringBuilder.appendHandoffRules() {
        appendLine("## Regras de entrega e handoff")
        appendLine("- $NO_ASSUMED_SUCCESS_RULE")
        appendLine("- $NO_ENFORCEMENT_DISCLAIMER")
        appendLine("- Nomes internos (`esclarecer`, `planejar`, `revisar`) não equivalem automaticamente a IDs do catálogo.")
        appendLine()
    }

    private fun StringBuilder.appendDelegationImpediment(
        unavailability: String?,
        allowSingleAgentFallback: Boolean,
    ) {
        appendLine("## Impedimento de delegação")
        appendLine("- $unavailability")
        if (allowSingleAgentFallback) {
            appendLine("- Alternativa permitida: executar as etapas abaixo em fluxo individual sequencial, mantendo as mesmas provas de aceite.")
        } else {
            appendLine("- Fluxo individual não foi oferecido porque este contrato não permite execução sem delegação.")
        }
        appendLine()
    }

    private fun StringBuilder.appendRoleContract(role: RoleContract) {
        val heading = role.title.ifBlank { role.roleId }
        appendLine("### $heading (`${role.roleId}`)")
        appendLine("- Produtor: `${role.producer}` -> Consumidor: `${role.consumer}`")
        val skillLabel = role.skillRef?.let { ref ->
            val dig = ref.digest?.let { ", digest=$it" }.orEmpty()
            "`${ref.id}` (v${ref.version}$dig)"
        } ?: "nenhuma (vínculo explícito opcional)"
        appendLine("- Skill vinculada: $skillLabel")
        if (role.requiredFields.isNotEmpty()) {
            appendLine("- Campos obrigatórios: ${role.requiredFields.joinToString(", ") { "`$it`" }}")
        }
        if (role.inputs.isNotEmpty()) {
            appendLine("- Entradas: ${role.inputs.entries.joinToString(", ") { "`${it.key}` <- `${it.value}`" }}")
        }
        if (role.outputs.isNotEmpty()) {
            appendLine("- Saídas: ${role.outputs.entries.joinToString(", ") { "`${it.key}` (${it.value.wireName})" }}")
        }
        if (role.acceptanceProof.isNotBlank()) {
            appendLine("- Prova de aceite: ${role.acceptanceProof}")
        }
        if (role.stopCondition.isNotBlank()) {
            appendLine("- Condição de parada: ${role.stopCondition}")
        }
        val writeScope = if (role.writePaths.isEmpty()) "somente leitura" else role.writePaths.joinToString(", ")
        appendLine("- Escopo de escrita: $writeScope")
        appendLine()
    }

    private fun StringBuilder.appendOpenPoints(validation: RoleContractValidationResult) {
        if (validation.issues.isEmpty() && validation.warnings.isEmpty()) return
        appendLine("## Pontos em aberto")
        validation.issues.forEach { appendLine("- [BLOQUEIO] ${it.summary}") }
        validation.warnings.forEach { appendLine("- [AVISO] $it") }
    }

    private fun renderModeLabel(mode: RoleContractMode): String = when (mode) {
        RoleContractMode.LocalRender -> "renderização local"
        RoleContractMode.DynamicEnhance -> "geração dinâmica"
        RoleContractMode.ManualPaste -> "cópia manual"
    }
}

/** Codec retrocompatível para contratos por papel (lê rascunhos legados sem campos novos). */
object RoleContractCodec {
    private val json = Json { ignoreUnknownKeys = true }

    fun encode(contracts: List<RoleContract>): String = buildJsonArray {
        contracts.forEach { add(encodeContract(it)) }
    }.toString()

    fun encodeContract(contract: RoleContract): JsonObject = buildJsonObject {
        put("roleId", contract.roleId)
        if (contract.title.isNotEmpty()) put("title", contract.title)
        contract.skillRef?.let { ref ->
            put(
                "skillRef",
                buildJsonObject {
                    put("id", ref.id)
                    put("version", ref.version)
                    ref.digest?.let { put("digest", it) }
                },
            )
        }
        put("mode", contract.mode.wireName)
        put("producer", contract.producer)
        put("consumer", contract.consumer)
        if (contract.requiredFields.isNotEmpty()) {
            put("requiredFields", buildJsonArray { contract.requiredFields.forEach { add(JsonPrimitive(it)) } })
        }
        if (contract.inputs.isNotEmpty()) {
            put("inputs", buildJsonObject { contract.inputs.forEach { (k, v) -> put(k, v) } })
        }
        if (contract.outputs.isNotEmpty()) {
            put("outputs", buildJsonObject { contract.outputs.forEach { (k, v) -> put(k, v.wireName) } })
        }
        if (contract.acceptanceProof.isNotEmpty()) put("acceptanceProof", contract.acceptanceProof)
        if (contract.stopCondition.isNotEmpty()) put("stopCondition", contract.stopCondition)
        if (contract.writePaths.isNotEmpty()) {
            put("writePaths", buildJsonArray { contract.writePaths.forEach { add(JsonPrimitive(it)) } })
        }
        if (contract.dependsOn.isNotEmpty()) {
            put("dependsOn", buildJsonArray { contract.dependsOn.forEach { add(JsonPrimitive(it)) } })
        }
    }

    fun decode(raw: String): List<RoleContract> {
        val arr = runCatching { json.parseToJsonElement(raw).jsonArray }.getOrNull() ?: return emptyList()
        return arr.mapIndexedNotNull { index, el ->
            runCatching { decodeContract(el.jsonObject, fallbackId = "papel-${index + 1}") }.getOrNull()
        }
    }

    fun decodeContract(obj: JsonObject, fallbackId: String = "papel-1"): RoleContract {
        val legacyName = obj.strOrEmpty("name")
        val legacyOwns = obj.strOrEmpty("owns")
        val legacyDepends = obj.strOrEmpty("dependsOn")
        val legacyDoneWhen = obj.strOrEmpty("doneWhen")
        val legacyReturns = obj.strOrEmpty("returns")
        val roleId = obj.strOrEmpty("roleId").ifBlank { legacyName.ifBlank { fallbackId } }

        val skillRef = (obj["skillRef"] as? JsonObject)?.let { sObj ->
            val id = sObj.strOrEmpty("id")
            val version = (sObj["version"] as? JsonPrimitive)?.intOrNull ?: 1
            val digest = (sObj["digest"] as? JsonPrimitive)?.contentOrNull
            if (id.isNotBlank()) SkillRef(id = id, version = version, digest = digest) else null
        }

        val requiredFields = (obj["requiredFields"] as? JsonArray)?.mapNotNull { it.jsonPrimitive.contentOrNull }.orEmpty()
        val inputs = (obj["inputs"] as? JsonObject)?.mapValues { (_, v) ->
            (v as? JsonPrimitive)?.contentOrNull.orEmpty()
        }.orEmpty()
        val outputs = (obj["outputs"] as? JsonObject)?.mapNotNull { (k, v) ->
            val rawType = (v as? JsonPrimitive)?.contentOrNull ?: return@mapNotNull null
            RoutineValueType.fromWire(rawType)?.let { k to it }
        }?.toMap().orEmpty().ifEmpty {
            legacyReturns.split(",", ";")
                .map { it.trim() }
                .filter { it.isNotEmpty() }
                .associateWith { RoutineValueType.Texto }
        }
        val writePaths = (obj["writePaths"] as? JsonArray)?.mapNotNull { it.jsonPrimitive.contentOrNull }.orEmpty()
            .ifEmpty {
                legacyOwns.split(",", ";").map { it.trim() }.filter { it.isNotEmpty() }
            }
        val dependsOn = when (val depsEl = obj["dependsOn"]) {
            is JsonArray -> depsEl.mapNotNull { it.jsonPrimitive.contentOrNull }
            else -> legacyDepends.split(",", ";").map { it.trim() }.filter { it.isNotEmpty() }
        }

        return RoleContract(
            roleId = roleId,
            title = obj.strOrEmpty("title").ifBlank { legacyName },
            skillRef = skillRef,
            mode = RoleContractMode.fromWire(obj.strOrEmpty("mode")),
            producer = obj.strOrEmpty("producer").ifBlank { roleId },
            consumer = obj.strOrEmpty("consumer").ifBlank { "usuario" },
            requiredFields = requiredFields,
            inputs = inputs,
            outputs = outputs,
            acceptanceProof = obj.strOrEmpty("acceptanceProof").ifBlank { legacyDoneWhen },
            stopCondition = obj.strOrEmpty("stopCondition"),
            writePaths = writePaths,
            dependsOn = dependsOn,
        )
    }

    private fun JsonObject.strOrEmpty(key: String): String = (this[key] as? JsonPrimitive)?.contentOrNull.orEmpty()
}
