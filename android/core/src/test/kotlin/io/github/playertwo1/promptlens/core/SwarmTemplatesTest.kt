package io.github.playertwo1.promptlens.core

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class SwarmTemplatesTest {
    @Test
    fun allSpecsContainExactlySevenOfficialTypesWithoutDebate() {
        val specs = allSwarmTemplateSpecs()
        assertEquals(7, specs.size)
        assertEquals(
            listOf(
                "swarm_parallel_impl",
                "swarm_cross_model",
                "swarm_investigation",
                "swarm_test_repair",
                "boost",
                "teamwork",
                "subagents",
            ),
            specs.map { it.id.wireName },
        )
        assertFalse(specs.any { it.id.wireName.contains("debate", ignoreCase = true) })
        assertEquals(4, specs.count { it.group == SwarmTemplateGroup.Swarm })
        assertEquals(3, specs.count { it.group == SwarmTemplateGroup.MultiAgent })
    }

    @Test
    fun structureSectionsMatchRustSpecsByteForByte() {
        assertEquals(
            listOf("Goal", "Named workers", "Workspace", "Constraints", "Verification"),
            swarmTemplateSpec(SwarmTemplateId.SwarmParallelImpl).structureSections,
        )
        assertEquals(
            listOf("Goal", "Modules", "Cross-model verifier", "Workspace", "Constraints", "Verification"),
            swarmTemplateSpec(SwarmTemplateId.SwarmCrossModel).structureSections,
        )
        assertEquals(
            listOf("Goal", "Hypotheses", "Shared board", "Constraints", "Output"),
            swarmTemplateSpec(SwarmTemplateId.SwarmInvestigation).structureSections,
        )
        assertEquals(
            listOf("Goal", "Failing packages", "Workspace", "Constraints", "Verification"),
            swarmTemplateSpec(SwarmTemplateId.SwarmTestRepair).structureSections,
        )
        assertEquals(
            listOf("Goal", "Focus areas", "Iterative pipeline", "Constraints", "Verification"),
            swarmTemplateSpec(SwarmTemplateId.Boost).structureSections,
        )
        assertEquals(
            listOf(
                "Goal",
                "Teamwork path",
                "Roles and gates",
                "Scope (what, not how)",
                "Milestones",
                "Constraints",
                "Verification",
            ),
            swarmTemplateSpec(SwarmTemplateId.Teamwork).structureSections,
        )
        assertEquals(
            listOf("Goal", "Scope", "Constraints", "Return format", "Verification"),
            swarmTemplateSpec(SwarmTemplateId.Subagents).structureSections,
        )
    }

    @Test
    fun specCapabilityFlagsMatchContract() {
        assertEquals(
            setOf(
                SwarmTemplateId.SwarmParallelImpl,
                SwarmTemplateId.SwarmCrossModel,
                SwarmTemplateId.SwarmTestRepair,
            ),
            allSwarmTemplateSpecs().filter { it.supportsWorkspaceIsolation }.map { it.id }.toSet(),
        )
        assertEquals(
            setOf(SwarmTemplateId.SwarmCrossModel),
            allSwarmTemplateSpecs().filter { it.supportsVerifierModel }.map { it.id }.toSet(),
        )
        assertEquals(
            setOf(SwarmTemplateId.Teamwork),
            allSwarmTemplateSpecs().filter { it.supportsTeamworkPath }.map { it.id }.toSet(),
        )
        assertEquals(
            setOf(SwarmTemplateId.Subagents),
            allSwarmTemplateSpecs().filter { it.supportsSubagentTarget }.map { it.id }.toSet(),
        )
        assertEquals(
            setOf(SwarmTemplateId.SwarmInvestigation),
            allSwarmTemplateSpecs().filter { it.readOnly }.map { it.id }.toSet(),
        )
    }

    @Test
    fun rendersAllSevenTemplatesInPtBrAndEn() {
        for (id in SwarmTemplateId.entries) {
            val spec = swarmTemplateSpec(id)
            val draft = SwarmPromptDraft(
                template = id,
                goal = "Refactor auth flow",
                slices = listOf("src/auth.rs", "src/session.rs").map { WorkerSlice(owns = it) },
                constraints = listOf("No new deps"),
            )
            val pt = renderSwarmPrompt(draft, lang = "pt-BR")
            val en = renderSwarmPrompt(draft, lang = "en")
            val expectedPrefix = if (id == SwarmTemplateId.Subagents) "@research" else spec.command
            assertTrue("pt prefix for $id: $pt", pt.startsWith(expectedPrefix))
            assertTrue("en prefix for $id: $en", en.startsWith(expectedPrefix))
            assertTrue(pt.contains("Refactor auth flow"))
            assertTrue(en.contains("Refactor auth flow"))
            assertTrue(pt.contains("Restrições"))
            assertTrue(en.contains("Constraints"))
            assertTrue(pt.contains("Verificação"))
            assertTrue(en.contains("Verification"))
        }
    }

    @Test
    fun emptyGoalUsesReadablePlaceholder() {
        val pt = renderSwarmPrompt(SwarmPromptDraft(template = SwarmTemplateId.Boost, goal = "   "), lang = "pt-BR")
        val en = renderSwarmPrompt(SwarmPromptDraft(template = SwarmTemplateId.Boost, goal = ""), lang = "en")
        assertTrue(pt.startsWith("/boost [Descreva o objetivo...]"))
        assertTrue(en.startsWith("/boost [Describe the goal...]"))
        assertTrue(renderSwarmPrompt(SwarmPromptDraft(template = SwarmTemplateId.Boost), lang = "").startsWith("/boost [Descreva o objetivo...]"))
    }

    @Test
    fun sanitizesSubagentTargetWithRustParity() {
        assertEquals("research", sanitizeSubagentTarget(""))
        assertEquals("research", sanitizeSubagentTarget("   "))
        assertEquals("research", sanitizeSubagentTarget("@@@   "))
        assertEquals("research", sanitizeSubagentTarget("---"))
        assertEquals("browser-agent", sanitizeSubagentTarget("  @@browser agent!  "))
        assertEquals("custom-qa_1.0", sanitizeSubagentTarget("custom-qa_1.0"))
        assertEquals("foobar", sanitizeSubagentTarget("foo:bar"))
        assertEquals("a-b", sanitizeSubagentTarget("a  !  b"))
        assertEquals("a-b", sanitizeSubagentTarget("a - b"))
        assertEquals("code-reviewer", sanitizeSubagentTarget("@@code reviewer!"))
        val rendered = renderSwarmPrompt(
            SwarmPromptDraft(
                template = SwarmTemplateId.Subagents,
                goal = "Check login flow",
                subagentTarget = "@@browser",
            ),
            lang = "en",
        )
        assertTrue(rendered.startsWith("@browser Check login flow"))
    }

    @Test
    fun omitsConstraintsWhenEmptyExceptReadOnlyAndTestRepair() {
        for (id in SwarmTemplateId.entries) {
            val pt = renderSwarmPrompt(SwarmPromptDraft(template = id, goal = "Obj"), lang = "pt-BR")
            val en = renderSwarmPrompt(SwarmPromptDraft(template = id, goal = "Obj"), lang = "en")
            val expectConstraints = id == SwarmTemplateId.SwarmInvestigation || id == SwarmTemplateId.SwarmTestRepair
            assertEquals("pt constraints for $id", expectConstraints, pt.contains("## Restrições"))
            assertEquals("en constraints for $id", expectConstraints, en.contains("## Constraints"))
        }
    }

    @Test
    fun rendersExactByteForByteParallelImplAndCrossModel() {
        val parallelPt = renderSwarmPrompt(
            SwarmPromptDraft(
                template = SwarmTemplateId.SwarmParallelImpl,
                goal = "Refatorar",
                slices = listOf("a.kt", "b.kt").map { WorkerSlice(owns = it) },
                constraints = listOf("Sem deps"),
                verification = "gradle test",
                workspaceIsolation = WorkspaceIsolation.Shared,
            ),
            lang = "pt-BR",
        )
        assertEquals(
            """
            /swarm Refatorar

            ## Workers e donos
            - `@a`: dono exclusivo de a.kt (implementação + testes locais).
            - `@b`: dono exclusivo de b.kt (implementação + testes locais).
            - `@verifier`: revisa diffs, confere regressões e executa os testes integrados.

            No brief de cada worker, complete o que faltar (o que possui, o que não toca, pronto quando e o que devolver) e dê um só dono a cada interface compartilhada.

            ## Workspace
            Workspace compartilhado (padrão do `/swarm`): cada worker edita apenas os arquivos atribuídos, sem sobreposição.

            ## Restrições
            - Sem deps

            ## Verificação
            gradle test
            Cada critério volta como passou, falhou ou não executado, com comando e saída; falha volta ao autor; no máximo 3 rodadas de correção, depois relate o que resta. O verificador confere ao menos um caso além dos testes existentes e não conserta o código. Ele recebe o pedido, os critérios, as decisões tomadas e a mudança, sem a justificativa do autor. Só reprova citando o critério violado e a prova (arquivo:linha ou saída); dúvida sem prova vira pergunta no relatório, não defeito. Não reabre decisão registrada no pedido. Worker ou verificador que falhou ou não respondeu conta como não executado, nunca como aprovado.
            """.trimIndent(),
            parallelPt,
        )

        val crossPt = renderSwarmPrompt(
            SwarmPromptDraft(
                template = SwarmTemplateId.SwarmCrossModel,
                goal = "Add cache layer",
                workspaceIsolation = WorkspaceIsolation.PerWorkerCopy,
                verifierModel = "claude-opus",
            ),
            lang = "pt-BR",
        )
        assertTrue(crossPt.contains("Cópias de trabalho isoladas por worker (worktree/branch separada). Integre os diffs apenas após verificação."))
        assertTrue(crossPt.contains("Use um verificador para cada 2 a 4 workers, no modelo `claude-opus`, para auditar diffs, race conditions, regressões e integridade dos testes antes de concluir."))

        val crossEn = renderSwarmPrompt(
            SwarmPromptDraft(
                template = SwarmTemplateId.SwarmCrossModel,
                goal = "Add cache layer",
                workspaceIsolation = WorkspaceIsolation.PerWorkerCopy,
                verifierModel = "claude-opus",
            ),
            lang = "en",
        )
        assertTrue(crossEn.contains("Isolated per-worker working copies (separate worktree/branch). Integrate diffs only after verification."))
        assertTrue(crossEn.contains("Use one verifier for every 2 to 4 workers, on model `claude-opus`, to audit diffs, race conditions, regressions, and test integrity before finishing."))
    }

    @Test
    fun rendersAllFourTeamworkPathsEmptyScopeAndIterativeSteps() {
        val emptyPt = renderSwarmPrompt(
            SwarmPromptDraft(
                template = SwarmTemplateId.Teamwork,
                goal = "Entrega",
                teamworkPath = TeamworkPath.IterativeCoding,
                slices = listOf("passo 1").map { WorkerSlice(owns = it) },
            ),
            lang = "pt-BR",
        )
        assertTrue(emptyPt.contains("## Caminho do Teamwork\nIterative coding (\"keep it small\") — entregas curtas e iterativas em escopo enxuto."))
        assertTrue(emptyPt.contains("Sem decomposição em múltiplos marcos: avance em ciclos curtos e iterativos mantendo o escopo enxuto, com revisão adversarial antes de encerrar."))
        assertTrue(emptyPt.contains("## Escopo (o quê, não o como)\nDefina o quê entregar (não prescreva o como): pergunte apenas decisões bloqueantes antes de iniciar os marcos."))
        assertTrue(emptyPt.contains("## Passos iterativos\n- passo 1"))
        assertFalse(emptyPt.contains("## Marcos"))
        assertFalse(emptyPt.contains("## Restrições"))

        val emptyEn = renderSwarmPrompt(
            SwarmPromptDraft(
                template = SwarmTemplateId.Teamwork,
                goal = "Delivery",
                teamworkPath = TeamworkPath.IterativeCoding,
                slices = listOf("step 1").map { WorkerSlice(owns = it) },
            ),
            lang = "en",
        )
        assertTrue(emptyEn.contains("No upfront multi-milestone decomposition: work in short iterative cycles within a tight scope, with adversarial review before finishing."))
        assertTrue(emptyEn.contains("Specify what to deliver (not how to implement it): interview only for blocking decisions before starting milestones."))
        assertTrue(emptyEn.contains("## Iterative steps\n- step 1"))
        assertFalse(emptyEn.contains("## Milestones"))
        assertFalse(emptyEn.contains("## Constraints"))

        val expectedEn = mapOf(
            TeamworkPath.DistributedCoding to "Distributed coding",
            TeamworkPath.IterativeCoding to "keep it small",
            TeamworkPath.DocumentReview to "Document review",
            TeamworkPath.MathProof to "Math proof",
        )
        for ((path, marker) in expectedEn) {
            val rendered = renderSwarmPrompt(
                SwarmPromptDraft(
                    template = SwarmTemplateId.Teamwork,
                    goal = "Deliver milestone set",
                    teamworkPath = path,
                    teamworkDone = "All gates approved",
                    teamworkKeep = "Public API unchanged",
                    teamworkCheck = "cargo test --workspace",
                    slices = listOf("M1").map { WorkerSlice(owns = it) },
                ),
                lang = "en",
            )
            assertTrue(rendered.startsWith("/teamwork "))
            assertTrue("missing $marker in $rendered", rendered.contains(marker))
            if (path == TeamworkPath.IterativeCoding) {
                assertTrue(rendered.contains("No upfront multi-milestone decomposition"))
                assertTrue(rendered.contains("## Iterative steps"))
            } else {
                assertTrue(rendered.contains("Sentinel"))
                assertTrue(rendered.contains("Success Auditor"))
                assertTrue(rendered.contains("## Milestones"))
            }
            assertTrue(rendered.contains("- Done when: All gates approved"))
            assertTrue(rendered.contains("- Keep / do not change: Public API unchanged"))
            assertTrue(rendered.contains("- How to check: cargo test --workspace"))
        }
    }

    @Test
    fun rendersReferenceContextSectionMatchingRust() {
        val pt = renderSwarmPrompt(
            SwarmPromptDraft(
                template = SwarmTemplateId.Boost,
                goal = "Otimizar",
                contextNotes = listOf("Arquitetura" to "Camada pura", "  " to "Nota sem titulo", "Vazio" to "   "),
            ),
            lang = "pt-BR",
        )
        assertTrue(
            pt.endsWith(
                "## Contexto de referência\n### Arquitetura\nCamada pura\n\n- Nota sem titulo",
            ),
        )
        assertFalse(pt.contains("Vazio"))

        val en = renderSwarmPrompt(
            SwarmPromptDraft(
                template = SwarmTemplateId.Boost,
                goal = "Optimize",
                contextNotes = listOf("Architecture" to "Pure layer", "" to "Untitled note"),
            ),
            lang = "en",
        )
        assertTrue(
            en.endsWith(
                "## Reference context\n### Architecture\nPure layer\n\n- Untitled note",
            ),
        )
    }

    @Test
    fun leanModeAppliesToBoostAndTeamworkOnly() {
        val boost = SwarmPromptDraft(
            template = SwarmTemplateId.Boost,
            goal = "Resolver deadlock",
            slices = listOf(WorkerSlice(owns = "pool.rs")),
            constraints = listOf("Sem deps"),
            leanMode = true,
        )
        val boostPt = renderSwarmPrompt(boost, "pt-BR")
        val boostEn = renderSwarmPrompt(boost, "en")
        assertTrue(boostPt.startsWith("/boost Resolver deadlock"))
        assertTrue(boostPt.contains("## Áreas críticas / hipóteses\n- pool.rs"))
        assertTrue(boostPt.contains("## Restrições\n- Sem deps"))
        assertTrue(boostPt.contains("## Verificação"))
        assertFalse(boostPt.contains("## Pipeline iterativo"))
        assertFalse(boostEn.contains("## Iterative pipeline"))

        val tw = SwarmPromptDraft(
            template = SwarmTemplateId.Teamwork,
            goal = "Entregar migração",
            teamworkDone = "Testes verdes",
            teamworkKeep = "API pública",
            teamworkCheck = "cargo test",
            slices = listOf(WorkerSlice(owns = "M1")),
            leanMode = true,
        )
        val twPt = renderSwarmPrompt(tw, "pt-BR")
        val twEn = renderSwarmPrompt(tw, "en")
        assertFalse(twPt.contains("Papéis e portões adversariais"))
        assertFalse(twEn.contains("Roles and adversarial gates"))
        for (role in listOf(
            "Sentinel",
            "Project Orchestrator",
            "Explorers",
            "Critic",
            "Challenger",
            "Auditor",
            "Success Auditor",
        )) {
            assertFalse("pt leaked role $role: $twPt", twPt.contains(role))
            assertFalse("en leaked role $role: $twEn", twEn.contains(role))
        }
        assertTrue(twPt.contains("## Caminho do Teamwork"))
        assertTrue(twPt.contains("## Escopo (o quê, não o como)"))
        assertTrue(twPt.contains("## Marcos\n- M1"))
        assertTrue(
            twPt.contains("Inclua uma verificação objetiva (comando, teste ou critério observável) para cada requisito."),
        )
        assertTrue(
            twEn.contains("Include an objective check (command, test, or observable criterion) for each requirement."),
        )

        for (id in listOf(
            SwarmTemplateId.SwarmParallelImpl,
            SwarmTemplateId.SwarmCrossModel,
            SwarmTemplateId.SwarmInvestigation,
            SwarmTemplateId.SwarmTestRepair,
            SwarmTemplateId.Subagents,
        )) {
            val normal = SwarmPromptDraft(template = id, goal = "Obj")
            val lean = normal.copy(leanMode = true)
            assertEquals(renderSwarmPrompt(normal, "pt-BR"), renderSwarmPrompt(lean, "pt-BR"))
            assertEquals(renderSwarmPrompt(normal, "en"), renderSwarmPrompt(lean, "en"))
        }
    }

    @Test
    fun adaptsAntigravitySubagentReturnsAndExternalTargets() {
        val cases = listOf(
            Triple("research", "o que foi lido (arquivos/fontes)", "what was read (files/sources)"),
            Triple("browser", "URLs/telas visitadas", "URLs/screens visited"),
            Triple("REVIEW", "achados agrupados por severidade", "findings grouped by severity"),
            Triple("@@test", "contagem de passou/falhou/não executado", "passed/failed/not-run counts"),
            Triple("subagent", "Execute esta tarefa autocontida em segundo plano", "Execute this self-contained task in the background"),
            Triple("custom-agent", "Execute esta tarefa autocontida em segundo plano", "Execute this self-contained task in the background"),
        )
        for ((target, needlePt, needleEn) in cases) {
            val draft = SwarmPromptDraft(
                template = SwarmTemplateId.Subagents,
                goal = "Tarefa",
                subagentTarget = target,
            )
            assertTrue("pt $target", renderSwarmPrompt(draft, "pt-BR").contains(needlePt))
            assertTrue("en $target", renderSwarmPrompt(draft, "en").contains(needleEn))
        }

        for (target in listOf(
            SwarmTarget.CodexSubagents,
            SwarmTarget.ClaudeSubagents,
            SwarmTarget.ClaudeAgentTeams,
        )) {
            assertEquals(target, SwarmTarget.fromWireName(target.wireName))
            val draft = SwarmPromptDraft(
                template = SwarmTemplateId.SwarmParallelImpl,
                target = target,
                goal = "Entregar feature",
            )
            val pt = renderSwarmPrompt(draft, "pt-BR")
            val en = renderSwarmPrompt(draft, "en")
            assertTrue(pt.startsWith("Entregar feature\n\n## Destino e coordenação"))
            assertTrue(en.startsWith("Entregar feature\n\n## Target and coordination"))
            assertFalse(pt.contains("/swarm"))
            assertFalse(pt.contains("/boost"))
            assertFalse(pt.contains("/teamwork"))
            assertFalse(pt.contains("@subagent"))
        }
    }

    @Test
    fun quickTemplateModeEmitsInteractivePlaceholdersAcrossAllTemplatesAndTargets() {
        for (id in SwarmTemplateId.entries) {
            for (target in SwarmTarget.entries) {
                val draft = SwarmPromptDraft(template = id, target = target)

                val plainPt = renderSwarmPrompt(draft, "pt-BR", SwarmRenderMode.PlainCopy)
                val plainEn = renderSwarmPrompt(draft, "en", SwarmRenderMode.PlainCopy)
                assertTrue(plainPt.contains("[Descreva o objetivo...]"))
                assertTrue(plainEn.contains("[Describe the goal...]"))
                assertFalse(plainPt.contains("{{textarea:objetivo}}"))
                assertFalse(plainEn.contains("{{textarea:goal}}"))

                val quickPt = renderSwarmPrompt(draft, "pt-BR", SwarmRenderMode.QuickTemplate)
                val quickEn = renderSwarmPrompt(draft, "en", SwarmRenderMode.QuickTemplate)
                assertTrue("pt goal $id/$target: $quickPt", quickPt.contains("{{textarea:objetivo}}"))
                assertTrue("en goal $id/$target: $quickEn", quickEn.contains("{{textarea:goal}}"))
                assertTrue("pt verify $id/$target: $quickPt", quickPt.contains("{{input?:verificacao}}"))
                assertTrue("en verify $id/$target: $quickEn", quickEn.contains("{{input?:verification}}"))
                assertFalse(quickPt.contains("[Descreva o objetivo...]"))
                assertFalse(quickEn.contains("[Describe the goal...]"))

                if (id == SwarmTemplateId.Teamwork && target == SwarmTarget.Antigravity) {
                    assertTrue(quickPt.contains("- Pronto quando: {{input?:pronto_quando}}"))
                    assertTrue(quickPt.contains("- Manter / não mudar: {{input?:manter}}"))
                    assertTrue(quickPt.contains("- Como verificar: {{input?:como_verificar}}"))
                    assertTrue(quickEn.contains("- Done when: {{input?:done_when}}"))
                    assertTrue(quickEn.contains("- Keep / do not change: {{input?:keep}}"))
                    assertTrue(quickEn.contains("- How to check: {{input?:how_to_check}}"))
                }
            }
        }

        val filled = SwarmPromptDraft(
            template = SwarmTemplateId.Teamwork,
            goal = "Ship v2",
            verification = "gradle test",
            teamworkDone = "All green",
        )
        val quick = renderSwarmPrompt(filled, "en", SwarmRenderMode.QuickTemplate)
        assertTrue(quick.contains("/teamwork Ship v2"))
        assertTrue(quick.contains("gradle test"))
        assertTrue(quick.contains("- Done when: All green"))
        assertFalse(quick.contains("{{textarea:goal}}"))
        assertFalse(quick.contains("{{input?:verification}}"))
        assertFalse(quick.contains("{{input?:done_when}}"))
    }
}
