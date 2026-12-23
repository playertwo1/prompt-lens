package io.github.playertwo1.promptlens.skills

import io.github.playertwo1.promptlens.agent.history.Decoded
import java.io.File
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class InterviewTest {
    private fun q(id: String, vararg depends: String) = Decision(id = id, question = "$id?", dependsOn = depends.toList())
    private fun reply(next: Decision?, vararg gaps: Decision, done: Boolean = false) = SkillReply(gaps.toList(), next, done, "")
    private val empty = Interview(SkillRef("questionario", 1), "Reduzir o tempo de atendimento")

    @Test
    fun changingAnAnswerSendsEverythingThatDependsOnItToReview() {
        val interview = empty.merge(reply(q("a"))).answer("a", "Triagem")
            .merge(reply(q("b", "a"))).answer("b", "Humano")
            .merge(reply(q("c", "b"))).answer("c", "Piloto")
            .merge(reply(q("d"))).answer("d", "Outra")
        val changed = interview.answer("a", "Busca", "mais simples")
        assertEquals(listOf("b", "c"), changed.open.map { it.id })
        assertEquals("Humano", changed.decisions[1].answer)
        assertEquals(DecisionStatus.Decided, changed.decisions[3].status)
        assertEquals(DecisionStatus.Decided, changed.keep("b").decisions[1].status)
    }

    @Test
    fun repeatingTheSameAnswerInvalidatesNothing() {
        val interview = empty.merge(reply(q("a"))).answer("a", "x").merge(reply(q("b", "a"))).answer("b", "y")
        assertTrue(interview.answer("a", " x ").open.isEmpty())
    }

    @Test
    fun theModelCannotRewriteAnAnswer() {
        val interview = empty.merge(reply(q("a"))).answer("a", "minha resposta")
        val merged = interview.merge(reply(Decision(id = "a", question = "trocada?", recommendation = "outra")))
        assertEquals("a?", merged.decisions.single().question)
        assertEquals("minha resposta", merged.decisions.single().answer)
        assertNull(merged.currentId)
        assertFalse(merged.exhausted)
    }

    @Test
    fun aGapMayDependOnTheQuestionOfTheSameRound() {
        val i = Interview(SkillRef("s", 1), "g").merge(reply(q("a"), q("b", "a")))
        assertEquals(setOf("b"), i.dependentsOf("a"))
    }

    @Test
    fun aCircularDependencyIsDropped() {
        val interview = empty.merge(reply(q("a"))).answer("a", "1").merge(reply(q("b", "a")))
            .merge(reply(null, q("b", "a"), done = true))
        // "a" foi respondida; "b" não pode virar dependência dela nem de si mesma.
        assertEquals(listOf("a"), interview.decisions[1].dependsOn)
        assertEquals(setOf("b"), interview.dependentsOf("a"))
        val pending = empty.merge(reply(q("x"), q("y"))).merge(reply(q("y", "x"))).merge(reply(q("x", "y")))
        assertTrue(pending.dependentsOf("x").none { it == "x" })
        assertTrue(pending.dependentsOf("y").isEmpty())
    }

    @Test
    fun skippingKeepsTheQuestionOpenAndDiscardedOptionsStay() {
        val options = listOf(DecisionOption("A"), DecisionOption("B"), DecisionOption("C"))
        val interview = empty.merge(reply(q("a").copy(options = options), q("prazo"))).answer("a", "B").skip("prazo")
        assertEquals(listOf("A", "C"), interview.decisions.first { it.id == "a" }.discarded.map { it.title })
        assertEquals(listOf("prazo"), interview.open.map { it.id })
        assertTrue(interview.open.single().skipped)
    }

    @Test
    fun aProposalIsStaleAfterAnotherAnswer() {
        val interview = empty.merge(reply(q("a"))).answer("a", "x").let { it.copy(proposal = Proposal("m", "planejar", it.revision)) }
        assertFalse(interview.proposalStale)
        assertTrue(interview.answer("a", "y").proposalStale)
    }

    @Test
    fun repliesAreReadInsideFencesAndAfterText() {
        val text = """
            Claro! Segue:
            ```json
            {"gaps":[{"id":"Prazo Final","question":"Qual o prazo? {em dias}"}],"next":{"id":"triagem","question":"Como \"triar\"?","recommendation":"Regras","options":[{"title":"Regras","detail":"barato"},{"title":"Regras"},{"title":""}],"dependsOn":["Prazo Final","??"]},"done":false}
            ```
        """.trimIndent()
        val reply = SkillProtocol.parseReply(text)!!
        assertEquals("prazo-final", reply.gaps.single().id)
        assertEquals("Como \"triar\"?", reply.next!!.question)
        assertEquals(listOf(DecisionOption("Regras", "barato")), reply.next.options)
        assertEquals(listOf("prazo-final"), reply.next.dependsOn)
        assertNull(SkillProtocol.parseReply("Não sei responder em JSON."))
        assertNull(SkillProtocol.parseReply("{\"next\":null,\"done\":false}"))
        assertNull(SkillProtocol.parseReply("{\"next\": {\"id\": \"x\", \"question\": \"cortad"))
    }

    @Test
    fun openItemsAlwaysReachTheDocument() {
        val interview = empty.merge(reply(q("a"), q("prazo"))).answer("a", "x")
        assertEquals("# Plano\n\n## Em aberto\n- prazo?", SkillProtocol.withOpenItems("# Plano\n", interview, "Em aberto"))
        assertEquals("Falta: prazo?", SkillProtocol.withOpenItems("Falta: prazo?", interview, "Em aberto"))
    }

    @Test
    fun aGuidanceSkillGetsTheRecordWithoutAnOutputFormat() {
        val plan = BuiltInSkills.all.first { it.id == BuiltInSkills.PLAN }
        val prompt = SkillProtocol.systemPrompt(plan.copy(capability = SkillCapability.GuidesChat), empty, "m")
        assertTrue("<<<REGISTRO_m" in prompt)
        assertFalse("Responda somente com" in prompt)
    }

    @Test
    fun theRecordGoesAsDataAndEachDecisionAppearsOnce() {
        val skill = BuiltInSkills.all.first { it.id == BuiltInSkills.PLAN }
        val interview = empty.merge(reply(q("a").copy(options = listOf(DecisionOption("X"), DecisionOption("Y"))))).answer("a", "X", "custa menos")
        val prompt = SkillProtocol.systemPrompt(skill, interview, "marca1")
        assertEquals(1, Regex("Decidido: X").findAll(prompt).count())
        assertTrue("Alternativas descartadas: Y" in prompt)
        assertTrue(prompt.indexOf("<<<REGISTRO_marca1") < prompt.indexOf("Reduzir o tempo"))
        assertTrue(prompt.endsWith("REGISTRO_marca1>>>"))
    }

    @Test
    fun scriptRevisionChangesIndependentlyOfAnswerRevision() {
        val answered = empty.merge(reply(q("a"))).answer("a", "Sim")
        val updated = answered.useSkill(SkillRef("questionario", 2, "0123456789abcdef"))
        assertEquals(answered.revision, updated.revision)
        assertEquals(1, updated.scriptRevision)
        assertEquals(2, updated.skill.version)
        assertEquals("0123456789abcdef", updated.skill.digest)
    }

    @Test
    fun builtInQuestionnaireAndGrillMeBumpedToVersion2() {
        val qSkill = BuiltInSkills.all.first { it.id == BuiltInSkills.QUESTIONNAIRE }
        val gSkill = BuiltInSkills.all.first { it.id == BuiltInSkills.GRILL_ME }
        assertEquals(2, qSkill.version)
        assertEquals(2, gSkill.version)
        assertEquals(16, qSkill.digest.length)
        assertEquals(16, gSkill.digest.length)
    }

    @Test
    fun inventedQuoteIsDiscardedAndDowngradesClaraToParcial() {
        val base = Interview(SkillRef("questionario", 2, "0123456789abcdef"), "Compartilhar documentos semanais")
            .merge(reply(q("acesso")))
            .answer("acesso", "Somente eu")
        val parsed = SkillProtocol.parseReply(
            """
            {
              "dimensions": [
                {"id": "objetivo", "state": "clara", "quote": "Compartilhar documentos semanais"},
                {"id": "atores", "state": "clara", "quote": "Somente eu"},
                {"id": "dados", "state": "clara", "quote": "texto inventado que nao existe"},
                {"id": "falhas", "state": "ausente", "quote": "outra invencao"}
              ],
              "next": null,
              "done": true,
              "summary": "ok"
            }
            """.trimIndent(),
        )!!
        val merged = base.merge(parsed)
        val byId = merged.dimensions.associateBy { it.id }
        assertEquals(DimensionState.Clara, byId.getValue(DimensionId.Objetivo).state)
        assertEquals("Compartilhar documentos semanais", byId.getValue(DimensionId.Objetivo).quote)
        assertEquals(DimensionState.Clara, byId.getValue(DimensionId.Atores).state)
        assertEquals("Somente eu", byId.getValue(DimensionId.Atores).quote)
        assertEquals(DimensionState.Parcial, byId.getValue(DimensionId.Dados).state)
        assertNull(byId.getValue(DimensionId.Dados).quote)
        assertEquals(DimensionState.Ausente, byId.getValue(DimensionId.Falhas).state)
        assertNull(byId.getValue(DimensionId.Falhas).quote)
    }

    @Test
    fun resolvedRemovesOnlyPendingQuestionsAndConflictsMovesDecidedToReviewWithoutAlteringAnswer() {
        val base = Interview(SkillRef("questionario", 2), "Compartilhar documentos")
            .merge(
                SkillProtocol.parseReply(
                    """
                    {
                      "gaps": [
                        {"id": "convite", "question": "Como convidar leitores externos?", "impact": 2},
                        {"id": "formato", "question": "Qual formato de arquivo?", "impact": 1}
                      ],
                      "next": {"id": "acesso", "question": "Quem pode acessar os documentos?", "impact": 3},
                      "done": false
                    }
                    """.trimIndent(),
                )!!,
            )
            .answer("acesso", "Somente eu")

        // "Somente eu" retira a pergunta pendente "convite" via resolved; tentar resolver "acesso" (já respondida) é ignorado.
        val afterResolved = base.merge(
            SkillProtocol.parseReply(
                """
                {
                  "resolved": ["convite", "acesso"],
                  "next": {"id": "retencao", "question": "Qual a retenção?", "impact": 2},
                  "done": false
                }
                """.trimIndent(),
            )!!,
        )
        assertFalse(afterResolved.decisions.any { it.id == "convite" })
        assertEquals("Somente eu", afterResolved.decisions.first { it.id == "acesso" }.answer)
        assertEquals(DecisionStatus.Decided, afterResolved.decisions.first { it.id == "acesso" }.status)
        assertEquals(listOf("retencao", "formato"), afterResolved.pendingByImpact.map { it.id })

        // conflicts leva decisão respondida para Review sem alterar a resposta da pessoa.
        val afterConflict = afterResolved.merge(
            SkillProtocol.parseReply(
                """
                {
                  "conflicts": ["acesso"],
                  "next": null,
                  "done": true
                }
                """.trimIndent(),
            )!!,
        )
        val acesso = afterConflict.decisions.first { it.id == "acesso" }
        assertEquals(DecisionStatus.Review, acesso.status)
        assertEquals("Somente eu", acesso.answer)
        assertEquals("acesso", afterConflict.currentId)
        assertFalse(afterConflict.exhausted)
    }

    @Test
    fun cycleStopsAtFiveQuestionsAndCompleteRequestGeneratesZeroQuestions() {
        val complete = empty.merge(SkillProtocol.parseReply("""{"next":null,"done":true,"summary":"Pedido completo."}""")!!)
        assertTrue(complete.decisions.isEmpty())
        assertTrue(complete.exhausted)
        assertNull(complete.currentId)

        var state = empty
        for (i in 1..5) {
            state = state.merge(reply(q("q$i"))).answer("q$i", "resp $i")
        }
        assertEquals(5, state.cycle!!.asked)
        assertTrue(state.cycle!!.reachedLimit)

        // 6ª pergunta não entra automaticamente como currentId enquanto não houver startNewRound().
        val sixth = state.merge(reply(q("q6")))
        assertNull(sixth.currentId)
        assertFalse(sixth.exhausted)
        assertTrue(sixth.decisions.any { it.id == "q6" && it.status == DecisionStatus.Pending })

        val nextRound = sixth.startNewRound().merge(reply(q("q6")))
        assertEquals("q6", nextRound.currentId)
        assertEquals(1, nextRound.cycle!!.asked)
    }

    @Test
    fun newFixtureEntrevistaJsonDecodesAndRoundTrips() {
        val file = generateSequence(File("").absoluteFile) { it.parentFile }
            .map { File(it, "docs/qa/spec-kit/fixtures/entrevista.json") }
            .first(File::exists)
        val cases = Json.parseToJsonElement(file.readText()).jsonObject.getValue("cases").jsonArray
        assertTrue(cases.isNotEmpty())
        cases.forEach { element ->
            val obj = element.jsonObject
            val name = obj.getValue("name").jsonPrimitive.content
            val value = obj.getValue("value").jsonObject
            val decoded = InterviewCodec.decode(value)
            assertTrue(name, decoded is Decoded.Ok)
            val interview = (decoded as Decoded.Ok).value
            assertEquals(name, decoded, InterviewCodec.decode(InterviewCodec.encode(interview)))
        }
    }
}
