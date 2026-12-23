package io.github.playertwo1.promptlens.skills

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
}
