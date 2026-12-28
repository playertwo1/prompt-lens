package io.github.playertwo1.promptlens.core

internal fun renderSwarmPromptInternal(
    draft: SwarmPromptDraft,
    lang: String,
    mode: SwarmRenderMode,
): String {
    val pt = isSwarmPt(lang)
    val spec = swarmTemplateSpec(draft.template)
    val out = StringBuilder()
    appendSwarmHeader(out, draft, spec, pt, mode)

    val contracts = draft.slices.map {
        WorkerSlice(
            name = it.name.rustTrim(),
            owns = it.owns.rustTrim(),
            avoid = it.avoid.rustTrim(),
            dependsOn = it.dependsOn.rustTrim(),
            doneWhen = it.doneWhen.rustTrim(),
            returns = it.returns.rustTrim(),
        )
    }.filter { it.owns.isNotEmpty() }

    if (draft.target != SwarmTarget.Antigravity) {
        appendExternalTargetBody(out, draft.target, contracts, pt)
    } else {
        appendAntigravityTemplateBody(out, draft, spec, contracts, pt, mode)
    }

    appendConstraintsSection(out, draft, spec, pt)
    appendVerificationSection(out, draft, pt, mode)
    appendContextNotesSection(out, draft, pt)
    return out.toString()
}

private fun appendSwarmHeader(
    out: StringBuilder,
    draft: SwarmPromptDraft,
    spec: SwarmPromptSpec,
    pt: Boolean,
    mode: SwarmRenderMode,
) {
    val goal = draft.goal.trim().ifEmpty {
        when (mode) {
            SwarmRenderMode.QuickTemplate -> if (pt) "{{textarea:objetivo}}" else "{{textarea:goal}}"
            SwarmRenderMode.PlainCopy -> if (pt) "[Descreva o objetivo...]" else "[Describe the goal...]"
        }
    }
    if (draft.target == SwarmTarget.Antigravity) {
        val lead = when (draft.template) {
            SwarmTemplateId.Subagents -> "@${sanitizeSubagentTarget(draft.subagentTarget)}"
            else -> spec.command
        }
        out.append(lead).append(' ').append(goal)
    } else {
        out.append(goal)
    }
}

private fun appendExternalTargetBody(
    out: StringBuilder,
    target: SwarmTarget,
    contracts: List<WorkerSlice>,
    pt: Boolean,
) {
    pushSection(
        out,
        if (pt) "Destino e coordenação" else "Target and coordination",
        externalTargetCoordination(target, pt),
    )
    if (contracts.isNotEmpty()) {
        pushSection(
            out,
            if (pt) "Fatias" else "Slices",
            externalSliceLines(contracts, pt).joinToString("\n"),
        )
    }
}

private fun appendAntigravityTemplateBody(
    out: StringBuilder,
    draft: SwarmPromptDraft,
    spec: SwarmPromptSpec,
    contracts: List<WorkerSlice>,
    pt: Boolean,
    mode: SwarmRenderMode,
) {
    val slices = contracts.map { it.owns }
    val prefix = if (draft.template == SwarmTemplateId.SwarmTestRepair) "fix" else "worker"
    val names = workerNames(contracts, prefix)

    when (draft.template) {
        SwarmTemplateId.SwarmParallelImpl -> appendParallelImplBody(out, contracts, names, pt)
        SwarmTemplateId.SwarmCrossModel -> appendCrossModelBody(out, draft, contracts, names, pt)
        SwarmTemplateId.SwarmInvestigation -> appendInvestigationBody(out, slices, pt)
        SwarmTemplateId.SwarmTestRepair -> appendTestRepairBody(out, contracts, names, pt)
        SwarmTemplateId.Boost -> appendBoostBody(out, draft, slices, pt)
        SwarmTemplateId.Teamwork -> appendTeamworkBody(out, draft, slices, pt, mode)
        SwarmTemplateId.Subagents -> appendSubagentsBody(out, draft, slices, pt)
    }

    if (spec.supportsWorkspaceIsolation) {
        pushSection(out, "Workspace", workspaceIsolationBody(draft.workspaceIsolation, pt))
    }
}

private fun appendParallelImplBody(
    out: StringBuilder,
    contracts: List<WorkerSlice>,
    names: List<String>,
    pt: Boolean,
) {
    var workersBody = if (contracts.isEmpty()) {
        if (pt) {
            "Crie 1 worker nomeado por arquivo/módulo independente, sem edições concorrentes no mesmo arquivo. Cada worker escreve os testes ao lado do próprio código e avisa o verificador ao concluir. Use um verificador para cada 2 a 4 workers."
        } else {
            "Spawn 1 named worker per independent file/module with no concurrent edits to the same file. Each worker adds tests alongside its code and pings the verifier when done. Use one verifier for every 2 to 4 workers."
        }
    } else {
        val duty = if (pt) {
            "revisa diffs, confere regressões e executa os testes integrados."
        } else {
            "reviews diffs, checks for regressions, and runs the integrated tests."
        }
        (workerLines(contracts, names, SwarmTemplateId.SwarmParallelImpl, pt) + verifierLines(names, duty, pt))
            .joinToString("\n")
    }
    briefGapNote(contracts, pt)?.let { workersBody += "\n\n$it" }
    pushSection(out, if (pt) "Workers e donos" else "Workers and ownership", workersBody)
}

private fun appendCrossModelBody(
    out: StringBuilder,
    draft: SwarmPromptDraft,
    contracts: List<WorkerSlice>,
    names: List<String>,
    pt: Boolean,
) {
    var modulesBody = if (contracts.isEmpty()) {
        if (pt) {
            "Divida o trabalho em módulos separados com um worker nomeado por módulo, sem edições concorrentes no mesmo arquivo."
        } else {
            "Split the work into separate modules with one named worker per module and no concurrent edits to the same file."
        }
    } else {
        workerLines(contracts, names, SwarmTemplateId.SwarmCrossModel, pt).joinToString("\n")
    }
    briefGapNote(contracts, pt)?.let { modulesBody += "\n\n$it" }
    pushSection(out, if (pt) "Módulos" else "Modules", modulesBody)

    val groups = verifierGroups(names)
    val handles = groups.joinToString(", ") { "`${it.first}`" }
    val who = crossModelVerifierLead(contracts.isEmpty(), handles, draft.verifierModel.trim(), pt)
    var verifierBody = if (pt) {
        "$who para auditar diffs, race conditions, regressões e integridade dos testes antes de concluir."
    } else {
        "$who to audit diffs, race conditions, regressions, and test integrity before finishing."
    }
    if (groups.size > 1) {
        val checks = if (pt) "confere" else "checks"
        for ((handle, workers) in groups) {
            verifierBody += "\n- `$handle`: $checks $workers."
        }
    }
    pushSection(out, if (pt) "Verificação entre modelos" else "Cross-model verification", verifierBody)
}

private fun appendInvestigationBody(out: StringBuilder, slices: List<String>, pt: Boolean) {
    var hypBody = if (pt) {
        "Crie workers somente leitura investigando hipóteses ou áreas separadas em paralelo. Cada worker posta evidências (arquivo:linha, logs, reproduções) no board compartilhado.\nPor hipótese, entregue evidência a favor, evidência contra, o teste que a refutaria e confiança (alta/média/baixa); separe fato de inferência."
    } else {
        "Spawn read-only workers investigating separate hypotheses or areas in parallel. Each worker posts evidence (file:line, logs, reproductions) to the shared board.\nFor each hypothesis, give evidence for, evidence against, the test that would refute it, and confidence (high/medium/low); separate fact from inference."
    }
    if (slices.isNotEmpty()) hypBody += "\n\n" + formatBullets(slices)
    pushSection(out, if (pt) "Hipóteses e áreas" else "Hypotheses and areas", hypBody)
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

private fun appendTestRepairBody(
    out: StringBuilder,
    contracts: List<WorkerSlice>,
    names: List<String>,
    pt: Boolean,
) {
    var pkgBody = if (contracts.isEmpty()) {
        if (pt) {
            "Execute a suíte completa, agrupe as falhas por pacote e atribua 1 worker nomeado por pacote quebrado. Use um verificador para cada 2 a 4 workers; ao terminar, acorde os verificadores para reexecutar a suíte inteira."
        } else {
            "Run the full test suite, group failures by package, and assign 1 named worker per failing package. Use one verifier for every 2 to 4 workers; once done, wake the verifiers to re-run the entire suite."
        }
    } else {
        val duty = if (pt) {
            "reexecuta a suíte completa e confirma que nenhuma asserção foi enfraquecida."
        } else {
            "re-runs the full suite and confirms no assertions were weakened."
        }
        (workerLines(contracts, names, SwarmTemplateId.SwarmTestRepair, pt) + verifierLines(names, duty, pt))
            .joinToString("\n")
    }
    briefGapNote(contracts, pt)?.let { pkgBody += "\n\n$it" }
    pushSection(out, if (pt) "Pacotes com falha" else "Failing packages", pkgBody)
}

private fun appendBoostBody(
    out: StringBuilder,
    draft: SwarmPromptDraft,
    slices: List<String>,
    pt: Boolean,
) {
    if (slices.isNotEmpty()) {
        pushSection(
            out,
            if (pt) "Áreas críticas / hipóteses" else "Focus areas / hypotheses",
            formatBullets(slices),
        )
    }
    if (!draft.leanMode) {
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
}

private fun teamworkPathDescription(path: TeamworkPath, pt: Boolean): String = when (path) {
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

private fun teamworkScopeLines(
    draft: SwarmPromptDraft,
    pt: Boolean,
    mode: SwarmRenderMode,
): List<String> {
    val done = draft.teamworkDone.trim()
    val keep = draft.teamworkKeep.trim()
    val check = draft.teamworkCheck.trim()
    val scopeLines = mutableListOf<String>()
    if (done.isNotEmpty()) scopeLines += if (pt) "- Pronto quando: $done" else "- Done when: $done"
    if (keep.isNotEmpty()) scopeLines += if (pt) "- Manter / não mudar: $keep" else "- Keep / do not change: $keep"
    if (check.isNotEmpty()) scopeLines += if (pt) "- Como verificar: $check" else "- How to check: $check"
    if (scopeLines.isNotEmpty()) return scopeLines

    return when (mode) {
        SwarmRenderMode.QuickTemplate -> if (pt) {
            listOf(
                "- Pronto quando: {{input?:pronto_quando}}",
                "- Manter / não mudar: {{input?:manter}}",
                "- Como verificar: {{input?:como_verificar}}",
            )
        } else {
            listOf(
                "- Done when: {{input?:done_when}}",
                "- Keep / do not change: {{input?:keep}}",
                "- How to check: {{input?:how_to_check}}",
            )
        }
        SwarmRenderMode.PlainCopy -> listOf(
            if (pt) {
                "Defina o quê entregar (não prescreva o como): pergunte apenas decisões bloqueantes antes de iniciar os marcos."
            } else {
                "Specify what to deliver (not how to implement it): interview only for blocking decisions before starting milestones."
            },
        )
    }
}

private fun appendTeamworkBody(
    out: StringBuilder,
    draft: SwarmPromptDraft,
    slices: List<String>,
    pt: Boolean,
    mode: SwarmRenderMode,
) {
    pushSection(
        out,
        if (pt) "Caminho do Teamwork" else "Teamwork path",
        teamworkPathDescription(draft.teamworkPath, pt),
    )
    if (!draft.leanMode) {
        pushSection(
            out,
            if (pt) "Papéis e portões adversariais" else "Roles and adversarial gates",
            teamworkRolesBody(draft.teamworkPath, pt),
        )
    }
    pushSection(
        out,
        if (pt) "Escopo (o quê, não o como)" else "Scope (what, not how)",
        teamworkScopeLines(draft, pt, mode).joinToString("\n"),
    )
    if (slices.isNotEmpty()) {
        pushSection(out, teamworkSlicesHeading(draft.teamworkPath, pt), formatBullets(slices))
    }
}

private fun appendSubagentsBody(
    out: StringBuilder,
    draft: SwarmPromptDraft,
    slices: List<String>,
    pt: Boolean,
) {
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
        subagentReturnBody(draft.subagentTarget, pt),
    )
}

private fun workspaceIsolationBody(isolation: WorkspaceIsolation, pt: Boolean): String = when (isolation) {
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

private fun appendConstraintsSection(
    out: StringBuilder,
    draft: SwarmPromptDraft,
    spec: SwarmPromptSpec,
    pt: Boolean,
) {
    val constraintLines = nonEmptyLines(draft.constraints).map { "- $it" }.toMutableList()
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
        pushSection(out, if (pt) "Restrições" else "Constraints", constraintLines.joinToString("\n"))
    }
}

private fun defaultVerificationBody(template: SwarmTemplateId, pt: Boolean): String = when (template) {
    SwarmTemplateId.SwarmInvestigation -> if (pt) {
        "Confirme que cada causa raiz apontada tem evidência direta (arquivo:linha ou reprodução) e que nenhum arquivo foi alterado."
    } else {
        "Confirm each reported root cause cites direct evidence (file:line or reproduction) and that no files were modified."
    }
    SwarmTemplateId.SwarmTestRepair -> if (pt) {
        "Reexecute a suíte completa de testes e reporte o resultado final de todos os pacotes."
    } else {
        "Re-run the full test suite and report the final outcome across all packages."
    }
    SwarmTemplateId.SwarmParallelImpl, SwarmTemplateId.SwarmCrossModel -> if (pt) {
        "Execute os testes e validações relevantes."
    } else {
        "Run the relevant tests and checks."
    }
    else -> if (pt) {
        "Execute os testes e validações relevantes e reporte exatamente os comandos rodados e seus resultados."
    } else {
        "Run the relevant tests and checks and report the exact commands executed and their results."
    }
}

private fun appendVerificationSection(
    out: StringBuilder,
    draft: SwarmPromptDraft,
    pt: Boolean,
    mode: SwarmRenderMode,
) {
    val checkedSwarm = draft.template == SwarmTemplateId.SwarmParallelImpl ||
        draft.template == SwarmTemplateId.SwarmCrossModel ||
        draft.template == SwarmTemplateId.SwarmTestRepair
    var verifyBody = draft.verification.trim().ifEmpty {
        when (mode) {
            SwarmRenderMode.QuickTemplate -> if (pt) "{{input?:verificacao}}" else "{{input?:verification}}"
            SwarmRenderMode.PlainCopy -> defaultVerificationBody(draft.template, pt)
        }
    }
    if (checkedSwarm) {
        verifyBody += "\n" + if (pt) {
            "Cada critério volta como passou, falhou ou não executado, com comando e saída; falha volta ao autor; no máximo 3 rodadas de correção, depois relate o que resta. O verificador confere ao menos um caso além dos testes existentes e não conserta o código. Ele recebe o pedido, os critérios, as decisões tomadas e a mudança, sem a justificativa do autor. Só reprova citando o critério violado e a prova (arquivo:linha ou saída); dúvida sem prova vira pergunta no relatório, não defeito. Não reabre decisão registrada no pedido. Worker ou verificador que falhou ou não respondeu conta como não executado, nunca como aprovado."
        } else {
            "Report each criterion as passed, failed, or not run, with command and output; failures go back to the author; at most 3 fix rounds, then report what remains. The verifier checks at least one case beyond the existing tests and does not fix the code. It receives the request, the criteria, the decisions made, and the change, without the author's justification. It fails a criterion only by citing it with proof (file:line or output); a doubt without proof becomes a question in the report, not a defect. It does not reopen decisions recorded in the request. A worker or verifier that failed or did not respond counts as not run, never as passed."
        }
    }
    if (draft.template == SwarmTemplateId.Teamwork && draft.leanMode) {
        verifyBody += "\n" + if (pt) {
            "Inclua uma verificação objetiva (comando, teste ou critério observável) para cada requisito."
        } else {
            "Include an objective check (command, test, or observable criterion) for each requirement."
        }
    }
    pushSection(out, if (pt) "Verificação" else "Verification", verifyBody)
}

private fun appendContextNotesSection(out: StringBuilder, draft: SwarmPromptDraft, pt: Boolean) {
    if (draft.contextNotes.isEmpty()) return
    val notes = draft.contextNotes.mapNotNull { (label, body) ->
        val b = body.trim()
        if (b.isEmpty()) return@mapNotNull null
        val l = label.trim()
        if (l.isEmpty()) "- $b" else "### $l\n$b"
    }.joinToString("\n\n")
    if (notes.isNotEmpty()) {
        pushSection(out, if (pt) "Contexto de referência" else "Reference context", notes)
    }
}
