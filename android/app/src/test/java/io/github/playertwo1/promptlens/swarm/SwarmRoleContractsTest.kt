package io.github.playertwo1.promptlens.swarm

import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.core.SwarmTarget
import io.github.playertwo1.promptlens.core.WorkerSlice
import io.github.playertwo1.promptlens.skills.BuiltInSkills
import io.github.playertwo1.promptlens.skills.SkillRef
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test

class SwarmRoleContractsTest {

    @Test
    fun c4_1_legacyWorkerSliceJsonRemainsReadableWithoutNewFields() {
        val legacyJson = """
            [
              {
                "name": "esclarecer",
                "owns": "docs/escopo.md",
                "dependsOn": "",
                "doneWhen": "Escopo claro",
                "returns": "escopo"
              },
              {
                "name": "planejar",
                "owns": "docs/plano.md",
                "dependsOn": "esclarecer",
                "doneWhen": "Plano pronto",
                "returns": "plano"
              }
            ]
        """.trimIndent()
        val decoded = RoleContractCodec.decode(legacyJson)
        assertEquals(2, decoded.size)
        assertEquals("esclarecer", decoded[0].roleId)
        assertNull(decoded[0].skillRef)
        assertEquals(RoleContractMode.LocalRender, decoded[0].mode)
        assertEquals(listOf("docs/escopo.md"), decoded[0].writePaths)
        assertEquals(listOf("esclarecer"), decoded[1].dependsOn)
        assertEquals("Plano pronto", decoded[1].acceptanceProof)

        val fromSlice = RoleContract.fromLegacySlice(
            WorkerSlice(name = "revisar", owns = "src/app", dependsOn = "planejar", doneWhen = "OK", returns = "parecer"),
            fallbackId = "fallback",
        )
        assertEquals("revisar", fromSlice.roleId)
        assertEquals(listOf("planejar"), fromSlice.dependsOn)
        assertNull(fromSlice.skillRef)
    }

    @Test
    fun c4_1_internalRoleNamesDoNotAutoMapToCatalogSkillRefs() {
        for (internalName in listOf("esclarecer", "planejar", "revisar")) {
            assertTrue(isInternalRoleName(internalName))
            assertNull(resolveCatalogSkillRefForInternalName(internalName))
        }
        val validation = RoleContractValidator.validate(pilotRoleContracts(), catalog = BuiltInSkills.all)
        assertTrue(validation.isValid)
        assertEquals(3, validation.warnings.size)
        assertTrue(validation.warnings.all { it.contains("não equivale automaticamente") })
    }

    @Test
    fun c4_3_validPilotFlowPreservesFieldsMethodOwnerAndDisclaimers() {
        val planSkill = BuiltInSkills.all.first { it.id == BuiltInSkills.PLAN }
        val reviewSkill = BuiltInSkills.all.first { it.id == BuiltInSkills.QUALITY_REVIEW }
        val contracts = pilotRoleContracts(
            esclarecerSkill = null,
            planejarSkill = planSkill.ref,
            revisarSkill = reviewSkill.ref,
        )
        val preview = RoleContractRenderer.render(
            goal = "Entregar módulo de busca",
            contracts = contracts,
            target = SwarmTarget.Antigravity,
            renderMode = RoleContractMode.LocalRender,
            catalog = BuiltInSkills.all,
        )
        assertTrue(preview.validation.isValid)
        assertTrue(preview.validation.canCopyAsMultiAgent)
        assertFalse(preview.enforcesExternalTarget)
        assertFalse(preview.startsAgents)
        assertEquals(3, preview.estimatedCalls)
        assertEquals(listOf("esclarecer", "planejar", "revisar"), preview.validation.orderedRoles.map { it.roleId })
        assertTrue(preview.markdown.contains(RoleContractRenderer.NO_ASSUMED_SUCCESS_RULE))
        assertTrue(preview.markdown.contains(RoleContractRenderer.NO_ENFORCEMENT_DISCLAIMER))
        assertTrue(preview.markdown.contains("Produtor: `esclarecer` -> Consumidor: `planejar`"))
        assertTrue(preview.markdown.contains("Produtor: `planejar` -> Consumidor: `revisar`"))
        assertTrue(preview.markdown.contains("`${planSkill.id}` (v${planSkill.version}, digest=${planSkill.digest})"))
        assertTrue(preview.markdown.contains("`${reviewSkill.id}` (v${reviewSkill.version}, digest=${reviewSkill.digest})"))
        assertFalse(preview.markdown.contains("[BLOQUEIO]"))
        assertTrue(preview.markdown.contains("[AVISO] O nome interno `esclarecer` não equivale automaticamente"))
    }

    @Test
    fun c4_3_removingScopeInputReportsMissingRequiredInput() {
        val contracts = pilotRoleContracts().map { role ->
            if (role.roleId == "planejar") {
                role.copy(inputs = role.inputs - "escopo")
            } else {
                role
            }
        }
        val result = RoleContractValidator.validate(contracts, catalog = BuiltInSkills.all)
        assertFalse(result.isValid)
        assertTrue(
            result.issues.any { it is RoleContractIssue.MissingRequiredInput && it.roleId == "planejar" && it.field == "escopo" },
        )
    }

    @Test
    fun c4_3_invertingReviewAndPlanDetectsOrderInversionAndCycle() {
        val base = pilotRoleContracts()
        val inverted = listOf(base[0], base[2], base[1]) // esclarecer -> revisar -> planejar
        val result = RoleContractValidator.validate(inverted, catalog = BuiltInSkills.all)
        assertFalse(result.isValid)
        assertTrue(
            result.issues.any { it is RoleContractIssue.OrderInversion && it.roleId == "revisar" && it.producerId == "planejar" },
        )

        val cyclic = base.map { role ->
            if (role.roleId == "esclarecer") role.copy(dependsOn = listOf("revisar")) else role
        }
        val cyclicResult = RoleContractValidator.validate(cyclic, catalog = BuiltInSkills.all)
        assertFalse(cyclicResult.isValid)
        assertTrue(cyclicResult.issues.any { it is RoleContractIssue.Cycle })
    }

    @Test
    fun c4_3_mismatchedSkillVersionOrDigestIsDetected() {
        val planSkill = BuiltInSkills.all.first { it.id == BuiltInSkills.PLAN }
        val wrongVersion = pilotRoleContracts(
            planejarSkill = SkillRef(planSkill.id, version = planSkill.version + 99, digest = planSkill.digest),
        )
        val versionResult = RoleContractValidator.validate(wrongVersion, catalog = BuiltInSkills.all)
        assertFalse(versionResult.isValid)
        assertTrue(
            versionResult.issues.any {
                it is RoleContractIssue.SkillVersionMismatch &&
                    it.roleId == "planejar" &&
                    it.expectedVersion == planSkill.version + 99 &&
                    it.actualVersion == planSkill.version
            },
        )

        val wrongDigest = pilotRoleContracts(
            planejarSkill = SkillRef(planSkill.id, version = planSkill.version, digest = "0000000000000000"),
        )
        val digestResult = RoleContractValidator.validate(wrongDigest, catalog = BuiltInSkills.all)
        assertFalse(digestResult.isValid)
        assertTrue(
            digestResult.issues.any {
                it is RoleContractIssue.SkillDigestMismatch &&
                    it.roleId == "planejar" &&
                    it.expectedDigest == "0000000000000000" &&
                    it.actualDigest == planSkill.digest
            },
        )
    }

    @Test
    fun c4_2_writeConflictBetweenRolesIsDetected() {
        val contracts = pilotRoleContracts().map { role ->
            when (role.roleId) {
                "planejar" -> role.copy(writePaths = listOf("src/auth/**"))
                "revisar" -> role.copy(writePaths = listOf("src/auth/login.kt"))
                else -> role
            }
        }
        val result = RoleContractValidator.validate(contracts, catalog = BuiltInSkills.all)
        assertFalse(result.isValid)
        assertTrue(
            result.issues.any {
                it is RoleContractIssue.WriteConflict &&
                    it.firstRoleId == "planejar" &&
                    it.secondRoleId == "revisar"
            },
        )
    }

    @Test
    fun c4_3_targetWithoutDelegationExplainsImpedimentAndOnlyOffersSingleAgentWhenAllowed() {
        val noDelegation = TargetDelegationCapability(
            status = TargetSupportStatus.Unavailable,
            supportsDelegation = false,
            note = "cliente sem suporte a subagentes",
            unavailabilityText = "Delegação indisponível neste destino.",
        )
        val blocked = RoleContractRenderer.render(
            goal = "Planejar refatoração",
            contracts = pilotRoleContracts(),
            target = SwarmTarget.CodexSubagents,
            targetCapability = noDelegation,
            allowSingleAgentFallback = false,
        )
        assertFalse(blocked.validation.canCopyAsMultiAgent)
        assertFalse(blocked.validation.canFallbackToSingleAgent)
        assertTrue(blocked.markdown.contains("## Impedimento de delegação"))
        assertTrue(blocked.markdown.contains("Delegação indisponível neste destino."))
        assertTrue(blocked.markdown.contains("Fluxo individual não foi oferecido"))

        val allowed = RoleContractRenderer.render(
            goal = "Planejar refatoração",
            contracts = pilotRoleContracts(),
            target = SwarmTarget.CodexSubagents,
            targetCapability = noDelegation,
            allowSingleAgentFallback = true,
        )
        assertFalse(allowed.validation.canCopyAsMultiAgent)
        assertTrue(allowed.validation.canFallbackToSingleAgent)
        assertTrue(allowed.markdown.contains("Alternativa permitida: executar as etapas abaixo em fluxo individual sequencial"))
    }

    @Test
    fun c4_5_rendersAcrossAllTargetsWithUnknownStatusAndDynamicCostDistinction() {
        val targets = listOf(
            SwarmTarget.Antigravity to TargetSupportStatus.Supported,
            SwarmTarget.CodexSubagents to TargetSupportStatus.Supported,
            SwarmTarget.ClaudeSubagents to TargetSupportStatus.Supported,
            SwarmTarget.ClaudeAgentTeams to TargetSupportStatus.Experimental,
        )
        for ((target, expectedStatus) in targets) {
            val preview = RoleContractRenderer.render(
                goal = "Revisar arquitetura",
                contracts = pilotRoleContracts(),
                target = target,
                renderMode = RoleContractMode.LocalRender,
            )
            assertEquals(expectedStatus, preview.targetSupport)
            assertTrue(preview.estimatedCostLabel.contains("Renderização local"))
            assertTrue(preview.markdown.contains(target.wireName))
            if (target == SwarmTarget.Antigravity) {
                assertTrue(preview.markdown.startsWith("/teamwork "))
            } else {
                assertFalse(preview.markdown.startsWith("/teamwork "))
            }
        }

        val unknownPreview = RoleContractRenderer.render(
            goal = "Revisar arquitetura",
            contracts = pilotRoleContracts(),
            target = SwarmTarget.ClaudeAgentTeams,
            renderMode = RoleContractMode.DynamicEnhance,
            targetCapability = TargetDelegationCapability(
                status = TargetSupportStatus.Unknown,
                supportsDelegation = true,
                note = "versão do cliente não verificada",
            ),
        )
        assertEquals(TargetSupportStatus.Unknown, unknownPreview.targetSupport)
        assertTrue(unknownPreview.estimatedCostLabel.contains("Geração dinâmica: 1 chamada para compor"))
        assertTrue(unknownPreview.markdown.contains("suporte: desconhecido"))
    }

    @Test
    fun c4_6_roundTripReopenCancellationAndS23ProjectVariantConstraint() = runTest {
        // Reabertura (round-trip completo de contratos com SkillRef).
        val planSkill = BuiltInSkills.all.first { it.id == BuiltInSkills.PLAN }
        val original = pilotRoleContracts(planejarSkill = planSkill.ref)
        val encoded = RoleContractCodec.encode(original)
        val reopened = RoleContractCodec.decode(encoded)
        assertEquals(original, reopened)

        // Cancelamento no enhancer com contratos por papel.
        val cancellingImprover = object : io.github.playertwo1.promptlens.editor.PromptImprover {
            override val source = io.github.playertwo1.promptlens.editor.ResultSource.Synthetic
            override suspend fun improve(
                payload: io.github.playertwo1.promptlens.editor.PreparedPayload,
            ): io.github.playertwo1.promptlens.editor.ImprovedText {
                throw CancellationException("cancelado pelo usuario")
            }
        }
        try {
            SwarmPromptEnhancer(cancellingImprover).enhance(
                draft = io.github.playertwo1.promptlens.core.SwarmPromptDraft(goal = "Validar C4"),
                mode = SwarmSelectionMode.Manual(io.github.playertwo1.promptlens.core.SwarmTemplateId.Teamwork),
                roleContracts = original,
            )
            fail("CancellationException deveria propagar")
        } catch (expected: CancellationException) {
            assertEquals("cancelado pelo usuario", expected.message)
        }

        // Restrição S23: variante de rotina continua vinculada exclusivamente a projectId (nunca projectName).
        val basePlan = SwarmPlan(
            id = "p-c4",
            version = 1,
            mode = SwarmMode.Parallel,
            goal = "Validar S23",
            budget = SwarmBudget(maxCalls = 4, maxConcurrency = 1, maxIterations = 1),
            tasks = emptyList(),
            projectId = "proj-a",
            projectName = "Projeto A",
        )
        val variantForA = privacyReviewVariant(pilotRoutine(), project = "proj-a")
        val resolvedForA = resolveProjectRoutine(pilotRoutine(), listOf(variantForA), routineVariantProjectId(basePlan))
        assertTrue(resolvedForA is ResolvedProjectRoutine.WithVariant)

        val sameNameDifferentId = basePlan.copy(projectId = "proj-b", projectName = "Projeto A")
        val resolvedForB = resolveProjectRoutine(pilotRoutine(), listOf(variantForA), routineVariantProjectId(sameNameDifferentId))
        assertTrue(resolvedForB is ResolvedProjectRoutine.Base)
        assertNull(routineVariantProjectId(basePlan.copy(projectId = null, projectName = "Projeto A")))
        // Garante que rotina base pode ser montada sem acionar SwarmEngine.
        val built = resolvedRoutinePlan(basePlan, pilotRoutine(), listOf(variantForA), SwarmSeat(AccountRef("a", "b"), "m"))
        assertEquals(4, built.tasks.size)
    }

    @Test
    fun c4_4_enhancerOmitsLongContractsWhenListIsEmptyAndIncludesCompactBlockWhenProvided() {
        val simple = SwarmDynamicPromptBuilder.build(
            draft = io.github.playertwo1.promptlens.core.SwarmPromptDraft(goal = "Corrigir typo"),
            mode = SwarmSelectionMode.Auto,
        )
        assertFalse(simple.system.contains("Contratos por papel (C4):"))

        val withContracts = SwarmDynamicPromptBuilder.build(
            draft = io.github.playertwo1.promptlens.core.SwarmPromptDraft(goal = "Planejar feature"),
            mode = SwarmSelectionMode.Manual(io.github.playertwo1.promptlens.core.SwarmTemplateId.Teamwork),
            roleContracts = pilotRoleContracts(),
        )
        assertTrue(withContracts.system.contains("Contratos por papel (C4):"))
        assertTrue(withContracts.system.contains(RoleContractRenderer.NO_ASSUMED_SUCCESS_RULE))
        assertTrue(withContracts.system.contains(RoleContractRenderer.NO_ENFORCEMENT_DISCLAIMER))
        assertTrue(withContracts.system.contains("um único comando inicial"))
    }
}
