package io.github.playertwo1.promptlens.editor

import io.github.playertwo1.promptlens.core.OptimizationTarget
import io.github.playertwo1.promptlens.core.SwarmTemplateId
import io.github.playertwo1.promptlens.skills.BuiltInSkills
import io.github.playertwo1.promptlens.skills.OriginKind
import io.github.playertwo1.promptlens.skills.OriginReason
import io.github.playertwo1.promptlens.skills.OriginSource
import io.github.playertwo1.promptlens.skills.SkillDynamicPromptBuilder
import io.github.playertwo1.promptlens.skills.SkillSelectionMode
import io.github.playertwo1.promptlens.swarm.SwarmSelectionMode
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PayloadBuilderTest {

    // Segredo fictício montado em tempo de execução; nunca aparece inteiro no código-fonte.
    private val fakeToken = "ghp_" + "SinteticoParaTeste" + "0123456789ABCDEF"

    private fun draft(
        text: String,
        level: Int = DEFAULT_CONTEXT_LEVEL,
        attachments: List<Attachment> = emptyList(),
        structureId: String? = null,
    ) = Draft(
        id = "draft-1",
        revision = 7L,
        text = text,
        mode = EditorMode.Auto,
        projectId = null,
        level = level,
        attachments = attachments,
        structureId = structureId,
    )

    private fun attachment(id: String, name: String, text: String) = Attachment(id, name, AttachmentKind.File, text)

    private fun ready(result: PayloadResult): PreparedPayload {
        if (result !is PayloadResult.Ready) throw AssertionError("esperava Ready e veio $result")
        return result.payload
    }

    @Test
    fun secretInDraftAndAttachmentNeverReachesSystemUserOrPreview() {
        val secretAttachment = attachment("a1", "config.env", "TOKEN=$fakeToken\nDEBUG=1")
        val payload = ready(
            PayloadBuilder().build(
                draft("Corrija o login. Use o token $fakeToken no teste.", attachments = listOf(secretAttachment)),
            ),
        )

        listOf(payload.system, payload.user, payload.preview).forEach { visible ->
            assertFalse("segredo vazou", visible.contains(fakeToken))
        }
        assertTrue(payload.maskedSecrets >= 2)
        assertTrue(payload.user.contains("[REDACTED"))
        val source = payload.sources.single { it.attachmentId == "a1" }
        assertTrue(source.maskedSecrets >= 1)
        assertEquals(1, payload.sources.count { it.attachmentId == null })
    }

    @Test
    fun removedAttachmentDoesNotAppearInPayload() {
        val keep = attachment("keep", "keep.kt", "fun manter() = 1")
        val removed = attachment("gone", "gone.kt", "fun removido() = 2")
        val withBoth = ready(PayloadBuilder().build(draft("pedido", attachments = listOf(keep, removed))))
        assertTrue(withBoth.user.contains("fun removido()"))

        val afterRemoval = ready(PayloadBuilder().build(draft("pedido", attachments = listOf(keep))))
        assertFalse(afterRemoval.user.contains("fun removido()"))
        assertFalse(afterRemoval.sources.any { it.attachmentId == "gone" })
        assertTrue(afterRemoval.user.contains("fun manter()"))
    }

    @Test
    fun oversizedAttachmentIsTruncatedAndMarkedInSources() {
        val big = attachment("big", "big.txt", "linha de texto\n".repeat(2_000))
        val payload = ready(PayloadBuilder().build(draft("pedido", level = 2, attachments = listOf(big)))) // Basic: 250 tokens

        val source = payload.sources.single { it.attachmentId == "big" }
        assertTrue(source.truncated)
        assertTrue(payload.usedTokens <= 250)
        assertTrue(payload.user.contains("trimmed to fit"))
        assertTrue(payload.omittedSources.isEmpty())
    }

    @Test
    fun attachmentThatDoesNotFitIsOmittedAndNamed() {
        // Basic (250 tokens): o primeiro consome ~190 tokens; sobram ~60 (< MIN_TRIM_ROOM_TOKENS=100), então o segundo é omitido.
        val tiny = attachment("tiny", "tiny.kt", (0 until 75).joinToString(" ") { "campo_$it" })
        val huge = attachment("huge", "huge.kt", (0 until 500).joinToString(" ") { "bloco_$it" })
        val payload = ready(PayloadBuilder().build(draft("pedido", level = 2, attachments = listOf(tiny, huge))))

        assertTrue(payload.sources.any { it.attachmentId == "tiny" })
        assertTrue("huge.kt" in payload.omittedSources)
        assertFalse(payload.user.contains("bloco_0"))
    }

    @Test
    fun customTokenBudgetAndEncodingPopulateTokenTree() {
        val a = attachment("a", "src/auth/login.kt", "fun login(user: String): Boolean = user.isNotBlank()\n")
        val b = attachment("b", "src/main.kt", "fun main() { println(\"PromptLens\") }\n")
        val payload = ready(
            PayloadBuilder(
                tokenEncoding = { io.github.playertwo1.promptlens.core.TokenEncoding.Cl100kBase },
                customTokenBudget = { 500 },
            ).build(draft("pedido", level = 2, attachments = listOf(a, b))),
        )

        assertEquals(500, payload.budgetTokens)
        assertEquals(io.github.playertwo1.promptlens.core.TokenEncoding.Cl100kBase, payload.tokenEncoding)
        assertTrue(payload.usedTokens > 0)
        assertEquals(payload.usedTokens, payload.tokenTree.tokens)
        assertEquals("src", payload.tokenTree.children.single().name)
    }

    @Test
    fun levelOffSendsDraftWithoutContextOrAttachments() {
        val payload = ready(
            PayloadBuilder().build(
                draft("pedido sem contexto", level = 1, attachments = listOf(attachment("a", "a.kt", "conteudo"))),
            ),
        )

        assertEquals(0, payload.level.budget)
        assertEquals(0, payload.usedChars)
        assertFalse(payload.user.contains("project_context"))
        assertFalse(payload.user.contains("conteudo"))
        assertEquals(listOf("a.kt"), payload.omittedSources)
        assertEquals(listOf<String?>(null), payload.sources.map { it.attachmentId })
        assertTrue(payload.user.contains("pedido sem contexto"))
    }

    @Test
    fun redactionFailureBlocksSendWithOwnReason() {
        val failing = object : Redactor {
            override fun text(text: String) = throw IllegalStateException("falha sintética")
            override fun attachment(name: String, text: String) = throw IllegalStateException("falha sintética")
        }
        val result = PayloadBuilder(failing).build(draft("pedido"))
        assertEquals(PayloadResult.Blocked(FailureReason.RedactionFailed), result)
    }

    @Test
    fun attachmentRedactionFailureAlsoBlocksWholeSend() {
        val failingOnAttachment = object : Redactor {
            override fun text(text: String) = CoreRedactor.text(text)
            override fun attachment(name: String, text: String) = throw IllegalStateException("falha sintética")
        }
        val result = PayloadBuilder(failingOnAttachment).build(
            draft("pedido", attachments = listOf(attachment("a", "a.kt", "x"))),
        )
        assertEquals(PayloadResult.Blocked(FailureReason.RedactionFailed), result)
    }

    @Test
    fun structureAppearsInSystemPrompt() {
        val payload = ready(PayloadBuilder().build(draft("criar login", structureId = "brief")))
        assertTrue(payload.system.contains("Acceptance criteria"))
    }

    @Test
    fun byteCountMatchesSystemAndUser() {
        val payload = ready(PayloadBuilder().build(draft("ação com acentuação: é ç ã")))
        assertEquals((payload.system + payload.user).toByteArray(Charsets.UTF_8).size, payload.bytes)
    }

    @Test
    fun refinementIncludesPreviousPromptAndInstructionAndRedactsSecrets() {
        val payload = ready(
            PayloadBuilder().build(
                draft = draft("corrigir src/busca.kt"),
                priorResult = "Prompt anterior com $fakeToken",
                refinement = "Restaure src/busca.kt sem usar $fakeToken",
            ),
        )

        assertTrue(payload.user.contains("<previous_prompt>"))
        assertTrue(payload.user.contains("<refinement_instruction>"))
        assertTrue(payload.user.contains("Restaure src/busca.kt"))
        listOf(payload.system, payload.user, payload.preview).forEach { visible ->
            assertFalse("segredo vazou no refinamento", visible.contains(fakeToken))
        }
        assertTrue(payload.maskedSecrets >= 2)
    }

    @Test
    fun redactionFailureInRefinementBlocksSend() {
        var calls = 0
        val failingOnRefinement = object : Redactor {
            override fun text(text: String): io.github.playertwo1.promptlens.core.RedactionReport {
                calls += 1
                if (calls == 3) error("falha no refinamento")
                return CoreRedactor.text(text)
            }

            override fun attachment(name: String, text: String) = CoreRedactor.attachment(name, text)
        }
        val result = PayloadBuilder(failingOnRefinement).build(
            draft = draft("pedido"),
            priorResult = "anterior",
            refinement = "ajuste",
        )
        assertEquals(PayloadResult.Blocked(FailureReason.RedactionFailed), result)
    }

    @Test
    fun skillSelectionInjectsDynamicDirectiveIntoSystemPrompt() {
        val off = ready(PayloadBuilder().build(draft("melhorar texto")))
        assertFalse(off.system.contains("motor dinâmico de Skills"))

        val manual = ready(
            PayloadBuilder().build(
                draft("criar plano de migração").copy(skillSelection = SkillSelectionMode.Manual(BuiltInSkills.PLAN)),
            ),
        )
        assertTrue(manual.system.contains("motor dinâmico de Skills"))
        assertTrue(manual.system.contains("Modo: MANUAL"))
        assertTrue(manual.system.contains(SkillDynamicPromptBuilder.DATA_START))

        val combined = ready(
            PayloadBuilder().build(
                draft("criar plano e revisar").copy(
                    skillSelection = SkillSelectionMode.Combined(listOf(BuiltInSkills.GRILL_ME, BuiltInSkills.PLAN)),
                ),
            ),
        )
        assertTrue(combined.system.contains("Modo: COMBINADO"))
        assertFalse(
            "Diretiva Combined do Melhorar não deve pedir seção AVISOS",
            combined.system.contains("AVISOS"),
        )

        val auto = ready(
            PayloadBuilder().build(
                draft("ajudar com tarefa").copy(skillSelection = SkillSelectionMode.Auto),
            ),
        )
        assertTrue(auto.system.contains("Modo: AUTOMÁTICO"))
        assertTrue(auto.system.contains(BuiltInSkills.REVIEW))
        assertFalse(
            "Diretiva do Melhorar não deve exigir cabeçalhos SKILLS:/PROMPT:",
            manual.system.contains("Formato de resposta obrigatório:") ||
                combined.system.contains("Formato de resposta obrigatório:") ||
                auto.system.contains("SKILLS: <ids"),
        )
    }

    @Test
    fun missingOrEmptySkillSelectionBlocksPayloadWithoutSilentFallback() {
        val missingManual = PayloadBuilder().build(
            draft("criar plano").copy(skillSelection = SkillSelectionMode.Manual("skill-removida")),
        )
        assertEquals(PayloadResult.Blocked(FailureReason.SkillUnavailable), missingManual)

        val missingCombined = PayloadBuilder().build(
            draft("criar plano").copy(
                skillSelection = SkillSelectionMode.Combined(listOf(BuiltInSkills.PLAN, "skill-removida")),
            ),
        )
        assertEquals(PayloadResult.Blocked(FailureReason.SkillUnavailable), missingCombined)

        val emptyCombined = PayloadBuilder().build(
            draft("criar plano").copy(skillSelection = SkillSelectionMode.Combined(emptyList())),
        )
        assertEquals(PayloadResult.Blocked(FailureReason.SkillUnavailable), emptyCombined)
    }

    @Test
    fun swarmSelectionInjectsDirectiveWithoutMetadataHeaders() {
        val off = ready(PayloadBuilder().build(draft("melhorar texto")))
        assertFalse(off.system.contains(SWARM_MARK))

        val modes = mapOf(
            SwarmSelectionMode.Manual(SwarmTemplateId.Boost) to "Modo: MANUAL",
            SwarmSelectionMode.Combined(listOf(SwarmTemplateId.SwarmInvestigation, SwarmTemplateId.Boost)) to "Modo: COMBINADO",
            SwarmSelectionMode.Auto to "Modo: AUTOMÁTICO",
        )
        modes.forEach { (mode, label) ->
            val payload = ready(PayloadBuilder().build(draft("corrigir fila de envio").copy(swarmSelection = mode)))
            assertTrue(payload.system.contains(SWARM_MARK))
            assertTrue(payload.system.contains(label))
            listOf("MODELOS:", "MOTIVO", "AVISOS", "PROMPT:", "Formato de resposta").forEach {
                assertFalse("$label não deve pedir $it", payload.system.contains(it))
            }
            assertFalse("Sem Skills não há harmonização", payload.system.contains(HARMONY_MARK))
            assertTrue(payload.systemContext.any { it.contains(SWARM_MARK) })
        }
    }

    @Test
    fun emptyCombinedSwarmBlocksPayload() {
        val result = PayloadBuilder().build(
            draft("criar plano").copy(swarmSelection = SwarmSelectionMode.Combined(emptyList())),
        )
        assertEquals(PayloadResult.Blocked(FailureReason.SwarmUnavailable), result)
    }

    @Test
    fun skillsAndSwarmWorkTogetherInOnePrompt() {
        val both = ready(
            PayloadBuilder().build(
                draft("migrar o banco").copy(
                    skillSelection = SkillSelectionMode.Manual(BuiltInSkills.PLAN),
                    swarmSelection = SwarmSelectionMode.Manual(SwarmTemplateId.Teamwork),
                ),
            ),
        )
        val order = listOf("motor dinâmico de Skills", SWARM_MARK, HARMONY_MARK).map { both.system.indexOf(it) }
        assertTrue("faltou diretiva: $order", order.all { it >= 0 })
        assertEquals(order.sorted(), order)
        assertTrue(both.user.contains("migrar o banco"))

        val onlySkills = ready(
            PayloadBuilder().build(draft("migrar o banco").copy(skillSelection = SkillSelectionMode.Auto)),
        )
        assertFalse(onlySkills.system.contains(HARMONY_MARK))
    }

    @Test
    fun swarmAvoidsBypassAndKeepsASingleLeadCommand() {
        assertEquals("/swarm", ready(PayloadBuilder().build(draft("/swarm"))).bypass)
        val bare = ready(PayloadBuilder().build(draft("/swarm").copy(swarmSelection = SwarmSelectionMode.Auto)))
        assertEquals(null, bare.bypass)
        assertTrue(bare.system.contains(SWARM_MARK))

        val typed = ready(
            PayloadBuilder().build(
                draft("/boost corrigir a fila").copy(
                    swarmSelection = SwarmSelectionMode.Manual(SwarmTemplateId.SwarmParallelImpl),
                ),
            ),
        )
        assertEquals("/boost", typed.activeCommand)
        assertTrue(typed.system.contains("Não acrescente nenhum outro comando"))
        assertFalse(typed.system.contains("Comece o prompt com `/swarm`"))
    }

    @Test
    fun originsRecordActiveSkillsSwarmAndHarmonyDirectives() {
        val off = ready(PayloadBuilder().build(draft("migrar fila")))
        assertFalse(off.origins.any { it.id.startsWith("skill:") || it.id.startsWith("swarm:") || it.id == "directives:harmony" })

        val bothManual = ready(
            PayloadBuilder().build(
                draft("migrar fila").copy(
                    skillSelection = SkillSelectionMode.Manual(BuiltInSkills.PLAN),
                    swarmSelection = SwarmSelectionMode.Manual(SwarmTemplateId.Teamwork),
                ),
            ),
        )
        val skillOrigin = bothManual.origins.single { it.id == "skill:${BuiltInSkills.PLAN}" }
        assertEquals(OriginKind.Skill, skillOrigin.kind)
        assertEquals(OriginSource.Embutida, skillOrigin.source)
        assertEquals(OriginReason.SKILL_ATIVA, skillOrigin.reason)
        assertTrue(skillOrigin.revision.isNotEmpty())

        val swarmOrigin = bothManual.origins.single { it.id == "swarm:${SwarmTemplateId.Teamwork.wireName}" }
        assertEquals(OriginKind.InstrucaoInterna, swarmOrigin.kind)
        assertEquals(OriginSource.Embutida, swarmOrigin.source)
        assertEquals(OriginReason.ENXAME_ATIVO, swarmOrigin.reason)
        assertTrue(swarmOrigin.revision.isNotEmpty())

        val harmonyOrigin = bothManual.origins.single { it.id == "directives:harmony" }
        assertEquals(OriginKind.InstrucaoInterna, harmonyOrigin.kind)
        assertEquals(OriginSource.Embutida, harmonyOrigin.source)
        assertEquals(OriginReason.DIRETIVAS_HARMONIA, harmonyOrigin.reason)
        assertTrue(harmonyOrigin.revision.isNotEmpty())

        val combinedAndAuto = ready(
            PayloadBuilder().build(
                draft("migrar fila").copy(
                    skillSelection = SkillSelectionMode.Combined(listOf(BuiltInSkills.GRILL_ME, BuiltInSkills.PLAN)),
                    swarmSelection = SwarmSelectionMode.Auto,
                ),
            ),
        )
        assertTrue(combinedAndAuto.origins.any { it.id == "skill:${BuiltInSkills.GRILL_ME}" })
        assertTrue(combinedAndAuto.origins.any { it.id == "skill:${BuiltInSkills.PLAN}" })
        assertTrue(combinedAndAuto.origins.any { it.id == "swarm:auto" && it.reason == OriginReason.ENXAME_ATIVO })
        assertTrue(combinedAndAuto.origins.any { it.id == "directives:harmony" })

        val onlyAutoSkill = ready(
            PayloadBuilder().build(
                draft("migrar fila").copy(skillSelection = SkillSelectionMode.Auto),
            ),
        )
        assertTrue(onlyAutoSkill.origins.any { it.id == "skill:auto" && it.revision.isNotEmpty() })
        assertFalse(onlyAutoSkill.origins.any { it.id == "directives:harmony" })
    }

    @Test
    fun systemPromptTargetUsesSystemMetaPromptAndFraming() {
        val payload = ready(
            PayloadBuilder().build(
                draft("Create a code reviewer assistant").copy(target = OptimizationTarget.SYSTEM_PROMPT),
            ),
        )
        assertTrue(payload.system.contains("reusable system prompts"))
        assertTrue(payload.user.contains("Rewrite the request above into the final reusable system prompt."))
    }

    @Test
    fun roleContractsOnlyAppearWhenProvidedAndKeepSingleCommandAndConflictRule() {
        val simple = ready(
            PayloadBuilder().build(
                draft("Corrigir erro de digitação").copy(swarmSelection = SwarmSelectionMode.Auto),
            ),
        )
        assertFalse(simple.system.contains("Contratos por papel (C4):"))

        val withConflict = io.github.playertwo1.promptlens.swarm.pilotRoleContracts().map { role ->
            when (role.roleId) {
                "planejar" -> role.copy(writePaths = listOf("src/core.kt"))
                "revisar" -> role.copy(writePaths = listOf("src/core.kt"))
                else -> role
            }
        }
        val payload = ready(
            PayloadBuilder(roleContracts = { withConflict }).build(
                draft("Planejar módulo").copy(swarmSelection = SwarmSelectionMode.Manual(SwarmTemplateId.Teamwork)),
            ),
        )
        assertTrue(payload.system.contains("Contratos por papel (C4):"))
        assertTrue(payload.system.contains("um único comando inicial"))
        assertTrue(payload.system.contains("uma só seção `## Pontos em aberto`"))
        assertTrue(payload.system.contains("Conflito de escrita"))
        assertTrue(payload.system.contains("Nenhuma etapa dependente pode presumir sucesso"))
    }

    private companion object {
        const val SWARM_MARK = "motor dinâmico de Enxame"
        const val HARMONY_MARK = "Skills e Enxame estão ativos juntos"
    }
}
