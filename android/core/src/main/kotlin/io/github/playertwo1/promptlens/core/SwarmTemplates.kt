package io.github.playertwo1.promptlens.core

import java.util.Locale

/** Agrupamento oficial dos modelos de prompt de enxame e padrões multiagente. */
enum class SwarmTemplateGroup {
    Swarm,
    MultiAgent,
}

/** Os 7 tipos oficiais de prompts multiagente do Antigravity (sem Debate). */
enum class SwarmTemplateId(val wireName: String) {
    SwarmParallelImpl("swarm_parallel_impl"),
    SwarmCrossModel("swarm_cross_model"),
    SwarmInvestigation("swarm_investigation"),
    SwarmTestRepair("swarm_test_repair"),
    Boost("boost"),
    Teamwork("teamwork"),
    Subagents("subagents"),
    ;

    companion object {
        fun fromWireName(wireName: String): SwarmTemplateId? =
            entries.firstOrNull { it.wireName == wireName }
    }
}

/** Caminhos de execução suportados pelo padrão `/teamwork`. */
enum class TeamworkPath {
    DistributedCoding,
    IterativeCoding,
    DocumentReview,
    MathProof,
}

/** Estratégia de isolamento de workspace para workers que editam arquivos em paralelo. */
enum class WorkspaceIsolation {
    Shared,
    PerWorkerCopy,
}

/** Especificação estática de um modelo de prompt multiagente. */
data class SwarmPromptSpec(
    val id: SwarmTemplateId,
    val group: SwarmTemplateGroup,
    val command: String,
    val supportsWorkspaceIsolation: Boolean,
    val supportsVerifierModel: Boolean,
    val supportsTeamworkPath: Boolean,
    val supportsSubagentTarget: Boolean,
    val readOnly: Boolean,
    val structureSections: List<String>,
)

/** Rascunho editável usado para renderizar um prompt reutilizável pronto para uso. */
data class SwarmPromptDraft(
    val template: SwarmTemplateId = SwarmTemplateId.SwarmParallelImpl,
    val goal: String = "",
    val slices: List<String> = emptyList(),
    val constraints: List<String> = emptyList(),
    val verification: String = "",
    val workspaceIsolation: WorkspaceIsolation = WorkspaceIsolation.Shared,
    val verifierModel: String = "",
    val teamworkPath: TeamworkPath = TeamworkPath.DistributedCoding,
    val teamworkDone: String = "",
    val teamworkKeep: String = "",
    val teamworkCheck: String = "",
    val subagentTarget: String = "research",
    val contextNotes: List<Pair<String, String>> = emptyList(),
)

private val ALL_SPECS: List<SwarmPromptSpec> = listOf(
    SwarmPromptSpec(
        id = SwarmTemplateId.SwarmParallelImpl,
        group = SwarmTemplateGroup.Swarm,
        command = "/swarm",
        supportsWorkspaceIsolation = true,
        supportsVerifierModel = false,
        supportsTeamworkPath = false,
        supportsSubagentTarget = false,
        readOnly = false,
        structureSections = listOf(
            "Goal",
            "Named workers",
            "Workspace",
            "Constraints",
            "Verification",
        ),
    ),
    SwarmPromptSpec(
        id = SwarmTemplateId.SwarmCrossModel,
        group = SwarmTemplateGroup.Swarm,
        command = "/swarm",
        supportsWorkspaceIsolation = true,
        supportsVerifierModel = true,
        supportsTeamworkPath = false,
        supportsSubagentTarget = false,
        readOnly = false,
        structureSections = listOf(
            "Goal",
            "Modules",
            "Cross-model verifier",
            "Workspace",
            "Constraints",
            "Verification",
        ),
    ),
    SwarmPromptSpec(
        id = SwarmTemplateId.SwarmInvestigation,
        group = SwarmTemplateGroup.Swarm,
        command = "/swarm",
        supportsWorkspaceIsolation = false,
        supportsVerifierModel = false,
        supportsTeamworkPath = false,
        supportsSubagentTarget = false,
        readOnly = true,
        structureSections = listOf(
            "Goal",
            "Hypotheses",
            "Shared board",
            "Constraints",
            "Output",
        ),
    ),
    SwarmPromptSpec(
        id = SwarmTemplateId.SwarmTestRepair,
        group = SwarmTemplateGroup.Swarm,
        command = "/swarm",
        supportsWorkspaceIsolation = true,
        supportsVerifierModel = false,
        supportsTeamworkPath = false,
        supportsSubagentTarget = false,
        readOnly = false,
        structureSections = listOf(
            "Goal",
            "Failing packages",
            "Workspace",
            "Constraints",
            "Verification",
        ),
    ),
    SwarmPromptSpec(
        id = SwarmTemplateId.Boost,
        group = SwarmTemplateGroup.MultiAgent,
        command = "/boost",
        supportsWorkspaceIsolation = false,
        supportsVerifierModel = false,
        supportsTeamworkPath = false,
        supportsSubagentTarget = false,
        readOnly = false,
        structureSections = listOf(
            "Goal",
            "Focus areas",
            "Iterative pipeline",
            "Constraints",
            "Verification",
        ),
    ),
    SwarmPromptSpec(
        id = SwarmTemplateId.Teamwork,
        group = SwarmTemplateGroup.MultiAgent,
        command = "/teamwork",
        supportsWorkspaceIsolation = false,
        supportsVerifierModel = false,
        supportsTeamworkPath = true,
        supportsSubagentTarget = false,
        readOnly = false,
        structureSections = listOf(
            "Goal",
            "Teamwork path",
            "Roles and gates",
            "Scope (what, not how)",
            "Milestones",
            "Constraints",
            "Verification",
        ),
    ),
    SwarmPromptSpec(
        id = SwarmTemplateId.Subagents,
        group = SwarmTemplateGroup.MultiAgent,
        command = "@subagent",
        supportsWorkspaceIsolation = false,
        supportsVerifierModel = false,
        supportsTeamworkPath = false,
        supportsSubagentTarget = true,
        readOnly = false,
        structureSections = listOf(
            "Goal",
            "Scope",
            "Constraints",
            "Return format",
            "Verification",
        ),
    ),
)

private val SPEC_BY_ID: Map<SwarmTemplateId, SwarmPromptSpec> =
    ALL_SPECS.associateBy { it.id }

/** Retorna a lista ordenada dos 7 modelos oficiais de prompt multiagente. */
fun allSwarmTemplateSpecs(): List<SwarmPromptSpec> = ALL_SPECS

/** Retorna a especificação estática do modelo [id]. */
fun swarmTemplateSpec(id: SwarmTemplateId): SwarmPromptSpec = SPEC_BY_ID.getValue(id)

/**
 * Sanitiza o identificador do subagente: remove `@` duplicados, converte espaços em `-` e descarta
 * caracteres inválidos (paridade exata com `crates/promptlens-core/src/swarm/templates.rs`).
 */
fun sanitizeSubagentTarget(raw: String): String {
    val stripped = raw.trim().trimStart('@')
    val out = StringBuilder(stripped.length)
    var pendingDash = false
    for (ch in stripped) {
        if (ch.isWhitespace()) {
            if (out.isNotEmpty()) {
                pendingDash = true
            }
        } else if (
            ch in 'a'..'z' ||
            ch in 'A'..'Z' ||
            ch in '0'..'9' ||
            ch == '-' ||
            ch == '_' ||
            ch == '.'
        ) {
            if (pendingDash && out.isNotEmpty() && out[out.length - 1] != '-' && ch != '-') {
                out.append('-')
            }
            pendingDash = false
            out.append(ch)
        }
    }
    val cleaned = out.toString().trim('-')
    return cleaned.ifEmpty { "research" }
}

private fun isPt(lang: String): Boolean {
    val lower = lang.trim().lowercase(Locale.ROOT)
    return lower.isEmpty() || lower.startsWith("pt")
}

private fun nonEmptyLines(items: List<String>): List<String> =
    items.map { it.trim() }.filter { it.isNotEmpty() }

private fun pushSection(out: StringBuilder, heading: String, body: String) {
    val trimmed = body.trim()
    if (trimmed.isEmpty()) return
    if (out.isNotEmpty()) {
        out.append("\n\n")
    }
    out.append("## ").append(heading).append('\n').append(trimmed)
}

private fun formatBullets(items: List<String>): String =
    items.joinToString("\n") { "- $it" }

/**
 * Renderiza um prompt reutilizável pronto para colar/usar. Nunca executa tarefas nem agentes.
 * Saída mantida idêntica byte-a-byte à implementação canônica em Rust.
 */
fun renderSwarmPrompt(draft: SwarmPromptDraft, lang: String = "pt-BR"): String {
    val pt = isPt(lang)
    val spec = swarmTemplateSpec(draft.template)

    val lead = when (draft.template) {
        SwarmTemplateId.Subagents -> "@${sanitizeSubagentTarget(draft.subagentTarget)}"
        else -> spec.command
    }

    val goalText = draft.goal.trim()
    val goal = goalText.ifEmpty {
        if (pt) "[Descreva o objetivo...]" else "[Describe the goal...]"
    }

    val out = StringBuilder().append(lead).append(' ').append(goal)

    val slices = nonEmptyLines(draft.slices)
    val constraints = nonEmptyLines(draft.constraints)
    val verification = draft.verification.trim()

    when (draft.template) {
        SwarmTemplateId.SwarmParallelImpl -> {
            val workersBody = if (slices.isEmpty()) {
                if (pt) {
                    "Crie 1 worker nomeado por arquivo/módulo independente, sem edições concorrentes no mesmo arquivo. Cada worker escreve os testes ao lado do próprio código e avisa o @verifier ao concluir."
                } else {
                    "Spawn 1 named worker per independent file/module with no concurrent edits to the same file. Each worker adds tests alongside its code and pings @verifier when done."
                }
            } else {
                val lines = slices.mapIndexed { i, s ->
                    if (pt) {
                        "- `worker-${i + 1}`: dono exclusivo de $s (implementação + testes locais)."
                    } else {
                        "- `worker-${i + 1}`: exclusive owner of $s (implementation + local tests)."
                    }
                }.toMutableList()
                lines += if (pt) {
                    "- `@verifier`: revisa diffs, confere regressões e executa os testes integrados."
                } else {
                    "- `@verifier`: reviews diffs, checks for regressions, and runs the integrated tests."
                }
                lines.joinToString("\n")
            }
            pushSection(
                out,
                if (pt) "Workers e donos" else "Workers and ownership",
                workersBody,
            )
        }

        SwarmTemplateId.SwarmCrossModel -> {
            val modulesBody = if (slices.isEmpty()) {
                if (pt) {
                    "Divida o trabalho em módulos separados com um worker nomeado por módulo, sem edições concorrentes no mesmo arquivo."
                } else {
                    "Split the work into separate modules with one named worker per module and no concurrent edits to the same file."
                }
            } else {
                slices.mapIndexed { i, s ->
                    if (pt) {
                        "- `worker-${i + 1}`: responsável por $s."
                    } else {
                        "- `worker-${i + 1}`: owns $s."
                    }
                }.joinToString("\n")
            }
            pushSection(
                out,
                if (pt) "Módulos" else "Modules",
                modulesBody,
            )

            val verifierModel = draft.verifierModel.trim()
            val verifierBody = if (verifierModel.isEmpty()) {
                if (pt) {
                    "Use `@verifier` em um modelo diferente dos workers para auditar diffs, race conditions, regressões e integridade dos testes antes de concluir."
                } else {
                    "Run `@verifier` on a different model than the workers to audit diffs, race conditions, regressions, and test integrity before finishing."
                }
            } else if (pt) {
                "Use `@verifier` no modelo `$verifierModel` para auditar diffs, race conditions, regressões e integridade dos testes antes de concluir."
            } else {
                "Run `@verifier` on model `$verifierModel` to audit diffs, race conditions, regressions, and test integrity before finishing."
            }
            pushSection(
                out,
                if (pt) "Verificação entre modelos" else "Cross-model verification",
                verifierBody,
            )
        }

        SwarmTemplateId.SwarmInvestigation -> {
            val hypBody = if (slices.isEmpty()) {
                if (pt) {
                    "Crie workers somente leitura investigando hipóteses ou áreas separadas em paralelo. Cada worker posta evidências (arquivo:linha, logs, reproduções) no board compartilhado."
                } else {
                    "Spawn read-only workers investigating separate hypotheses or areas in parallel. Each worker posts evidence (file:line, logs, reproductions) to the shared board."
                }
            } else {
                formatBullets(slices)
            }
            pushSection(
                out,
                if (pt) "Hipóteses e áreas" else "Hypotheses and areas",
                hypBody,
            )
            pushSection(
                out,
                if (pt) "Board compartilhado e síntese" else "Shared board and synthesis",
                if (pt) {
                    "Cruze as descobertas no board compartilhado, descarte hipóteses refutadas e consolide um ranking de causas raiz com evidências e correções recomendadas."
                } else {
                    "Cross-check findings on the shared board, eliminate disproven hypotheses, and consolidate a ranked list of root causes with evidence and recommended fixes."
                },
            )
        }

        SwarmTemplateId.SwarmTestRepair -> {
            val pkgBody = if (slices.isEmpty()) {
                if (pt) {
                    "Execute a suíte completa, agrupe as falhas por pacote e atribua 1 worker nomeado por pacote quebrado. Ao terminar, acorde `@verifier` para reexecutar a suíte inteira."
                } else {
                    "Run the full test suite, group failures by package, and assign 1 named worker per failing package. Once done, wake `@verifier` to re-run the entire suite."
                }
            } else {
                val lines = slices.mapIndexed { i, s ->
                    if (pt) {
                        "- `fix-${i + 1}`: corrige falhas em $s."
                    } else {
                        "- `fix-${i + 1}`: repairs failures in $s."
                    }
                }.toMutableList()
                lines += if (pt) {
                    "- `@verifier`: reexecuta a suíte completa e confirma que nenhuma asserção foi enfraquecida."
                } else {
                    "- `@verifier`: re-runs the full suite and confirms no assertions were weakened."
                }
                lines.joinToString("\n")
            }
            pushSection(
                out,
                if (pt) "Pacotes com falha" else "Failing packages",
                pkgBody,
            )
        }

        SwarmTemplateId.Boost -> {
            if (slices.isNotEmpty()) {
                pushSection(
                    out,
                    if (pt) "Áreas críticas / hipóteses" else "Focus areas / hypotheses",
                    formatBullets(slices),
                )
            }
            pushSection(
                out,
                if (pt) "Pipeline iterativo" else "Iterative pipeline",
                if (pt) {
                    "1. Implementação ou investigação inicial com análise de causa raiz.\n2. Rodadas de desafio e melhoria tentando quebrar a tentativa anterior (casos de borda, race conditions, invariantes).\n3. Verificação independente pelo orquestrador antes de encerrar."
                } else {
                    "1. Initial implementation or investigation grounded in root-cause analysis.\n2. Challenge and refinement rounds actively trying to break the prior attempt (edge cases, race conditions, invariants).\n3. Independent verification by the orchestrator before finishing."
                },
            )
        }

        SwarmTemplateId.Teamwork -> {
            val pathDesc = when (draft.teamworkPath) {
                TeamworkPath.DistributedCoding -> if (pt) {
                    "Distributed coding — projeto multi-marco com workers paralelos coordenados."
                } else {
                    "Distributed coding — multi-milestone project with coordinated parallel workers."
                }
                TeamworkPath.IterativeCoding -> if (pt) {
                    "Iterative coding (\"keep it small\") — entregas curtas e iterativas em escopo enxuto."
                } else {
                    "Iterative coding (\"keep it small\") — short iterative deliveries within a tight scope."
                }
                TeamworkPath.DocumentReview -> if (pt) {
                    "Document review — revisão estruturada de documentos/especificações com auditoria."
                } else {
                    "Document review — structured document/spec review with independent auditing."
                }
                TeamworkPath.MathProof -> if (pt) {
                    "Math proof — desenvolvimento e verificação rigorosa de prova matemática."
                } else {
                    "Math proof — rigorous derivation and verification of a mathematical proof."
                }
            }
            pushSection(
                out,
                if (pt) "Caminho do Teamwork" else "Teamwork path",
                pathDesc,
            )

            val rolesBody = when (draft.teamworkPath) {
                TeamworkPath.IterativeCoding -> if (pt) {
                    "Sem decomposição em múltiplos marcos: avance em ciclos curtos e iterativos mantendo o escopo enxuto, com revisão adversarial antes de encerrar."
                } else {
                    "No upfront multi-milestone decomposition: work in short iterative cycles within a tight scope, with adversarial review before finishing."
                }
                TeamworkPath.DocumentReview -> if (pt) {
                    "Sentinel, Explorers e revisores analisam o documento/especificação; Critic, Challenger, Auditor e Success Auditor validam rigor, lacunas e consistência antes da aprovação."
                } else {
                    "Sentinel, Explorers, and reviewers analyze the document/spec; Critic, Challenger, Auditor, and Success Auditor validate rigor, gaps, and consistency before approval."
                }
                TeamworkPath.MathProof -> if (pt) {
                    "Sentinel e provadores desenvolvem os lemas e passos da demonstração; Critic, Challenger, Auditor e Success Auditor verificam cada passo de forma adversarial."
                } else {
                    "Sentinel and provers develop the lemmas and proof steps; Critic, Challenger, Auditor, and Success Auditor verify each step adversarially."
                }
                TeamworkPath.DistributedCoding -> if (pt) {
                    "Sentinel, Project Orchestrator, Explorers e Workers executam os marcos; Critic, Challenger, Auditor e Success Auditor revisam de forma adversarial antes de cada avanço."
                } else {
                    "Sentinel, Project Orchestrator, Explorers, and Workers execute milestones; Critic, Challenger, Auditor, and Success Auditor run adversarial gates before each advance."
                }
            }
            pushSection(
                out,
                if (pt) "Papéis e portões adversariais" else "Roles and adversarial gates",
                rolesBody,
            )

            val done = draft.teamworkDone.trim()
            val keep = draft.teamworkKeep.trim()
            val check = draft.teamworkCheck.trim()
            val scopeLines = mutableListOf<String>()
            if (done.isNotEmpty()) {
                scopeLines += if (pt) "- Pronto quando: $done" else "- Done when: $done"
            }
            if (keep.isNotEmpty()) {
                scopeLines += if (pt) "- Manter / não mudar: $keep" else "- Keep / do not change: $keep"
            }
            if (check.isNotEmpty()) {
                scopeLines += if (pt) "- Como verificar: $check" else "- How to check: $check"
            }
            if (scopeLines.isEmpty()) {
                scopeLines += if (pt) {
                    "Defina o quê entregar (não prescreva o como): pergunte apenas decisões bloqueantes antes de iniciar os marcos."
                } else {
                    "Specify what to deliver (not how to implement it): interview only for blocking decisions before starting milestones."
                }
            }
            pushSection(
                out,
                if (pt) "Escopo (o quê, não o como)" else "Scope (what, not how)",
                scopeLines.joinToString("\n"),
            )
            if (slices.isNotEmpty()) {
                val slicesHeading = if (draft.teamworkPath == TeamworkPath.IterativeCoding) {
                    if (pt) "Passos iterativos" else "Iterative steps"
                } else if (pt) {
                    "Marcos"
                } else {
                    "Milestones"
                }
                pushSection(out, slicesHeading, formatBullets(slices))
            }
        }

        SwarmTemplateId.Subagents -> {
            if (slices.isNotEmpty()) {
                pushSection(
                    out,
                    if (pt) "Escopo da delegação" else "Delegation scope",
                    formatBullets(slices),
                )
            }
            pushSection(
                out,
                if (pt) "Contexto isolado e retorno" else "Isolated context and return format",
                if (pt) {
                    "Execute esta tarefa autocontida em segundo plano com contexto isolado e retorne um relatório objetivo com evidências (caminhos, trechos relevantes, conclusões e próximos passos) ao agente principal."
                } else {
                    "Execute this self-contained task in the background with isolated context and return a concise report with evidence (paths, relevant excerpts, conclusions, and next steps) to the main agent."
                },
            )
        }
    }

    if (spec.supportsWorkspaceIsolation) {
        val ws = when (draft.workspaceIsolation) {
            WorkspaceIsolation.Shared -> if (pt) {
                "Workspace compartilhado (padrão do `/swarm`): cada worker edita apenas os arquivos atribuídos, sem sobreposição."
            } else {
                "Shared workspace (default for `/swarm`): each worker edits only its assigned files with no overlap."
            }
            WorkspaceIsolation.PerWorkerCopy -> if (pt) {
                "Cópias de trabalho isoladas por worker (worktree/branch separada). Integre os diffs apenas após verificação."
            } else {
                "Isolated per-worker working copies (separate worktree/branch). Integrate diffs only after verification."
            }
        }
        pushSection(out, "Workspace", ws)
    }

    val constraintLines = constraints.map { "- $it" }.toMutableList()
    if (spec.readOnly) {
        constraintLines.add(
            0,
            if (pt) {
                "- Somente leitura: não modifique nenhum arquivo do repositório."
            } else {
                "- Read-only: do not modify any repository files."
            },
        )
    }
    if (draft.template == SwarmTemplateId.SwarmTestRepair) {
        constraintLines.add(
            0,
            if (pt) {
                "- Não remova, ignore nem enfraqueça asserções para fazer testes passarem."
            } else {
                "- Do not delete, skip, or weaken assertions to make tests pass."
            },
        )
    }
    if (constraintLines.isNotEmpty()) {
        pushSection(
            out,
            if (pt) "Restrições" else "Constraints",
            constraintLines.joinToString("\n"),
        )
    }

    val defaultVerify = when (draft.template) {
        SwarmTemplateId.SwarmInvestigation -> if (pt) {
            "Confirme que cada causa raiz apontada tem evidência direta (arquivo:linha ou reprodução) e que nenhum arquivo foi alterado."
        } else {
            "Confirm each reported root cause cites direct evidence (file:line or reproduction) and that no files were modified."
        }
        SwarmTemplateId.SwarmTestRepair -> if (pt) {
            "Reexecute a suíte completa de testes via `@verifier` e reporte o resultado final de todos os pacotes."
        } else {
            "Re-run the full test suite via `@verifier` and report the final outcome across all packages."
        }
        else -> if (pt) {
            "Execute os testes e validações relevantes e reporte exatamente os comandos rodados e seus resultados."
        } else {
            "Run the relevant tests and checks and report the exact commands executed and their results."
        }
    }
    pushSection(
        out,
        if (pt) "Verificação" else "Verification",
        verification.ifEmpty { defaultVerify },
    )

    if (draft.contextNotes.isNotEmpty()) {
        val notes = draft.contextNotes.mapNotNull { (label, body) ->
            val b = body.trim()
            if (b.isEmpty()) return@mapNotNull null
            val l = label.trim()
            if (l.isEmpty()) "- $b" else "### $l\n$b"
        }.joinToString("\n\n")
        if (notes.isNotEmpty()) {
            pushSection(
                out,
                if (pt) "Contexto de referência" else "Reference context",
                notes,
            )
        }
    }

    return out.toString()
}
