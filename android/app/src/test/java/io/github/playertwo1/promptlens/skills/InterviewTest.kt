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
    fun s11RecommendationNeverBecomesVerdictAndSourcelessFactBecomesAssumption() {
        val base = Interview(SkillRef(BuiltInSkills.ASSESS, 1), "Sincronizar entrevistas entre dispositivos")
        val parsed = SkillProtocol.parseReply(
            """
            {
              "assessment": {
                "facts": [
                  {"text": "Usuários editam no celular e no computador", "source": "Relato interno"},
                  {"text": "A maioria quer sincronização em tempo real", "source": ""}
                ],
                "assumptions": ["Uso diário em dois aparelhos"],
                "gaps": ["Sem evidência de demanda fora do piloto"],
                "experiment": {
                  "action": "Medir exportação manual por 14 dias",
                  "abandon": "Menos de 20% exportando mais de uma vez"
                },
                "recommendation": "experimentar",
                "verdict": "avancar",
                "specSessionId": "forged-id"
              },
              "next": null,
              "done": true,
              "summary": "Avaliação concluída."
            }
            """.trimIndent(),
        )!!
        val merged = base.merge(parsed)
        val a = merged.assessment!!
        assertEquals(listOf(AssessmentFact("Usuários editam no celular e no computador", "Relato interno")), a.facts)
        assertEquals(
            listOf("Uso diário em dois aparelhos", "A maioria quer sincronização em tempo real"),
            a.assumptions,
        )
        assertEquals(listOf("Sem evidência de demanda fora do piloto"), a.gaps)
        assertEquals("Medir exportação manual por 14 dias", a.experiment!!.action)
        assertEquals("Menos de 20% exportando mais de uma vez", a.experiment!!.abandon)
        assertEquals(AssessmentVerdict.Experimentar, a.recommendation)
        // Recomendação e tentativa de veredito do modelo nunca viram veredito da pessoa.
        assertNull(a.verdict)
        assertNull(a.specSessionId)

        // Decisão vazia mantém a revisão intacta.
        val kept = merged.recordVerdict(null, null)
        assertEquals(merged.revision, kept.revision)
        assertEquals(a, kept.assessment)
    }

    @Test
    fun s13QuoteIsCheckedLiterallyExceptAusenciaAndInapplicableRequiresReason() {
        val base = Interview(SkillRef(BuiltInSkills.QUALITY_REVIEW, 1), "Sincronizar rapidamente mesmo offline")
        val parsed = SkillProtocol.parseReply(
            """
            {
              "findings": [
                {
                  "id": "prazo",
                  "kind": "ausencia",
                  "domain": "criterios",
                  "why": "Não define o prazo máximo para sincronizar.",
                  "question": "Qual o prazo máximo após reconectar?"
                },
                {
                  "id": "offline",
                  "kind": "ambiguidade",
                  "domain": "excecoes",
                  "quote": "mesmo offline",
                  "why": "Não define a condição de reconexão.",
                  "question": "Como tratar conflitos ao reconectar?"
                },
                {
                  "id": "inventado",
                  "kind": "contradicao",
                  "domain": "escopo",
                  "quote": "trecho que nao existe no texto",
                  "why": "Falsa contradição.",
                  "question": "Qual?"
                }
              ],
              "next": null,
              "done": true,
              "summary": "Dois achados reais."
            }
            """.trimIndent(),
        )!!
        val merged = base.merge(parsed)
        assertEquals(listOf("prazo", "offline"), merged.findings.map { it.id })
        assertNull(merged.findings.first { it.id == "prazo" }.quote)
        assertEquals("mesmo offline", merged.findings.first { it.id == "offline" }.quote)
        // O texto da pessoa não foi alterado pelo modelo.
        assertEquals("Sincronizar rapidamente mesmo offline", merged.goal)

        // Inaplicável exige motivo.
        assertNull(merged.markFindingInapplicable("offline", "   "))
        val inapp = merged.markFindingInapplicable("offline", "Escopo somente local nesta entrega")!!
        assertEquals(FindingStatus.Inaplicavel, inapp.findings.first { it.id == "offline" }.status)
        assertEquals("Escopo somente local nesta entrega", inapp.findings.first { it.id == "offline" }.note)

        // Exportação leva as pendências restantes.
        val exported = inapp.exportPromptWithPendingFindings("Pendências")
        assertTrue(exported.contains("Qual o prazo máximo após reconectar?"))
        assertFalse(exported.contains("Como tratar conflitos ao reconectar?"))
    }

    @Test
    fun s14WithoutStepsAndObservedOnlyCollectAndUncertainAndRegressionRequiresSameConfig() {
        val base = Interview(SkillRef(BuiltInSkills.INVESTIGATE_BUG, 1), "Perda da última resposta após reiniciar")
        // Sem steps/observed: só coleta, causa incerta, não permite aprovar nem gerar correção.
        val missingRepro = base.merge(
            SkillProtocol.parseReply(
                """
                {
                  "bug": {
                    "version": "1.4.0",
                    "diagnosis": {
                      "evidence": [],
                      "hypothesis": "Perda de gravação",
                      "rival": "Modo privado",
                      "certain": true,
                      "collect": ["Capturar passos mínimos e log de encerramento"]
                    },
                    "approved": true,
                    "before": {"config": "Android 15", "result": "fail"},
                    "after": {"config": "Android 15", "result": "pass"}
                  },
                  "next": null,
                  "done": true
                }
                """.trimIndent(),
            )!!,
        )
        val b0 = missingRepro.bug!!
        assertFalse(b0.hasReproduction)
        assertFalse(b0.approved)
        assertNull(b0.before)
        assertNull(b0.after)
        assertFalse(b0.diagnosis!!.certain)
        assertNull(b0.diagnosis.hypothesis)
        assertNull(b0.diagnosis.rival)
        assertEquals(listOf("Capturar passos mínimos e log de encerramento"), b0.diagnosis.collect)
        assertNull(missingRepro.bugFixPrompt())
        assertFalse(missingRepro.approveBugDiagnosis(true).bug!!.approved)

        // Com passos e observado, mas sem evidência/log: causa segue incerta.
        val withRepro = missingRepro.updateBugReport(
            environment = "Android 15",
            steps = "1. Enviar mensagem\n2. Fechar app\n3. Reabrir",
            expected = "Última resposta mantida",
            observed = "Última resposta sumiu após reiniciar",
            frequency = "sempre",
        ).merge(
            SkillProtocol.parseReply(
                """
                {
                  "bug": {
                    "diagnosis": {
                      "evidence": [],
                      "hypothesis": "Flush pendente ao encerrar",
                      "rival": "Sessão privada",
                      "certain": true,
                      "collect": ["Coletar logcat ao fechar"]
                    }
                  },
                  "next": null,
                  "done": true
                }
                """.trimIndent(),
            )!!,
        )
        assertTrue(withRepro.bug!!.hasReproduction)
        assertFalse(withRepro.bug!!.diagnosis!!.certain)
        assertNull(withRepro.bugFixPrompt())

        // Aprovação libera o prompt de correção; teste só posterior não comprova regressão.
        val approved = withRepro.approveBugDiagnosis(true)
        assertTrue(approved.bug!!.approved)
        assertTrue(approved.bugFixPrompt()!!.contains("Sem prova de regressão"))
        val onlyAfter = approved.recordBugProof(before = null, after = RegressionProof("Android 15", "pass"))
        assertFalse(onlyAfter.bug!!.regressionProven)
        val diffConfig = approved.recordBugProof(
            before = RegressionProof("Android 14", "fail"),
            after = RegressionProof("Android 15", "pass"),
        )
        assertFalse(diffConfig.bug!!.regressionProven)
        val sameConfig = approved.recordBugProof(
            before = RegressionProof("Android 15", "fail"),
            after = RegressionProof("Android 15", "pass"),
        )
        assertTrue(sameConfig.bug!!.regressionProven)
        assertTrue(sameConfig.bugFixPrompt()!!.contains("Prova de regressão confirmada"))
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

    @Test
    fun s14ApprovalFallsWhenReportOrDiagnosisChanges() {
        val report = BugInvestigation(steps = "1. abrir", observed = "sumiu")
        val base = Interview(SkillRef(BuiltInSkills.INVESTIGATE_BUG, 1), "Bug", bug = report)
        assertFalse(base.approveBugDiagnosis(true).bug!!.approved) // sem diagnóstico não há o que aprovar

        val diagnosis = BugDiagnosis(evidence = listOf("log"), hypothesis = "Gravação perdida")
        val approved = base.copy(bug = report.copy(diagnosis = diagnosis)).approveBugDiagnosis(true)
        assertTrue(approved.bug!!.approved)
        assertEquals(approved, approved.updateBugReport())
        assertFalse(approved.updateBugReport(steps = "1. fechar").bug!!.approved)

        fun reply(d: BugDiagnosis) = SkillReply(emptyList(), null, true, "", bug = BugInvestigation(diagnosis = d))
        assertTrue(approved.merge(reply(diagnosis)).bug!!.approved)
        assertFalse(approved.merge(reply(diagnosis.copy(hypothesis = "Outra"))).bug!!.approved)
    }

    @Test
    fun s13SelectiveReevaluationIgnoresFindingsThatWereNotSent() {
        fun finding(id: String, why: String = "falta") =
            QualityFinding(id, FindingKind.Ausencia, "criterios", null, why, "Qual?")
        val base = Interview(
            SkillRef(BuiltInSkills.QUALITY_REVIEW, 1), "Pedido",
            findings = listOf(finding("a"), finding("b")),
        ).prepareReevaluation(listOf("a"))
        val merged = base.merge(
            SkillReply(emptyList(), null, true, "", resolved = listOf("a", "b"), findings = listOf(finding("b", "x"), finding("c"))),
        )
        assertEquals(FindingStatus.Corrigido, merged.findings.first { it.id == "a" }.status)
        assertEquals(finding("b"), merged.findings.first { it.id == "b" })
        assertEquals(2, merged.findings.size)
    }
}
