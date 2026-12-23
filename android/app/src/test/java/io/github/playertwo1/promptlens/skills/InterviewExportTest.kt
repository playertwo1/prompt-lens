package io.github.playertwo1.promptlens.skills

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class InterviewExportTest {
    private val labels = InterviewExportLabels("Decisões", "Pedido", "Decididas", "Em aberto", "Motivo", "Descartadas", "antes")

    private fun interview() = Interview(
        skill = SkillRef("questionario", 1),
        goal = "Organizar a triagem",
        decisions = listOf(
            Decision("dono", "Quem faz a triagem?", options = listOf(DecisionOption("Plantão"), DecisionOption("Rodízio"))),
            Decision("prazo", "Qual é o prazo?", dependsOn = listOf("dono")),
            Decision("canal", "Qual canal?"),
        ),
    )

    @Test
    fun `exporta motivo, descartadas, revisao e aberto`() {
        val changed = interview().answer("dono", "Plantão", "já existe escala").answer("prazo", "Um dia").answer("dono", "Rodízio", "divide a carga")
        val text = changed.toMarkdown(labels)
        assertTrue(text, text.contains("### Quem faz a triagem?\n\nRodízio\n\n- Motivo: divide a carga\n- Descartadas: Plantão"))
        assertTrue(text, text.contains("- Qual é o prazo? (antes: Um dia)"))
        assertTrue(text, text.contains("- Qual canal?"))
    }

    @Test
    fun `sem decisao nao cria secao vazia`() {
        assertFalse(interview().toMarkdown(labels).contains("## Decididas"))
    }

    @Test
    fun `diferenca por linha preserva os dois textos`() {
        val before = "a\nb\nc"
        val after = "a\nx\nc\nd"
        val diff = lineDiff(before, after)
        assertEquals(before, diff.filter { it.kind != DiffKind.Added }.joinToString("\n") { it.text })
        assertEquals(after, diff.filter { it.kind != DiffKind.Removed }.joinToString("\n") { it.text })
        assertEquals(2, diff.count { it.kind == DiffKind.Same })
    }

    @Test
    fun `texto longo demais ainda mostra os dois lados`() {
        val before = List(2_000) { "a$it" }.joinToString("\n")
        val diff = lineDiff(before, before + "\nfim")
        assertEquals(2_000, diff.count { it.kind == DiffKind.Removed })
        assertEquals(2_001, diff.count { it.kind == DiffKind.Added })
    }

    @Test
    fun `rodada vira texto de leitura e texto comum nao`() {
        val json = """{"next":{"id":"a","question":"Quem decide?","context":"Falta um dono.","options":[{"title":"Plantão","detail":"rápido"},{"title":"Rodízio"}]},"done":false}"""
        assertEquals("Falta um dono.\n\nQuem decide?\n\n• Plantão: rápido\n• Rodízio", SkillProtocol.readable(json))
        assertNull(SkillProtocol.readable("Olá"))
    }

    @Test
    fun `exporta avaliacao S11, pendencias S13 e investigacao S14 no markdown`() {
        val withAll = Interview(
            skill = SkillRef(BuiltInSkills.QUALITY_REVIEW, 1),
            goal = "Sincronizar rapidamente mesmo offline",
            assessment = IdeaAssessment(
                facts = listOf(AssessmentFact("Uso offline diário", "Entrevistas")),
                assumptions = listOf("Sincronização automática desejada"),
                gaps = listOf("Sem evidência de demanda"),
                experiment = AssessmentExperiment("Contar exportações", "Menos de 3"),
                recommendation = AssessmentVerdict.Experimentar,
                verdict = AssessmentVerdict.Adiar,
                reason = "Aguardar piloto",
            ),
            findings = listOf(
                QualityFinding("prazo", FindingKind.Ausencia, "criterios", null, "Falta prazo", "Qual o prazo?", FindingStatus.Pendente),
                QualityFinding("ok", FindingKind.Ambiguidade, "escopo", "offline", "Já tratado", "?", FindingStatus.Corrigido),
            ),
            bug = BugInvestigation(
                steps = "1. Enviar\n2. Reiniciar",
                observed = "Sumiu",
                approved = true,
                after = RegressionProof("Android 15", "pass"),
            ),
        )
        val md = withAll.toMarkdown(labels)
        assertTrue(md, md.contains("Uso offline diário (Entrevistas)"))
        assertTrue(md, md.contains("Veredito: adiar — Aguardar piloto"))
        assertTrue(md, md.contains("Qual o prazo?"))
        assertFalse(md, md.contains("Já tratado"))
        assertTrue(md, md.contains("Sem prova de regressão"))
    }
}
