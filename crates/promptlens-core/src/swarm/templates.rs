//! Modelos reutilizáveis de prompts para enxames e padrões multiagente.
//!
//! Os 7 tipos oficiais cobrem `/swarm`, `/boost`, `/teamwork` e `@subagent`
//! (sem `Debate`). Tudo aqui é puro: apenas monta texto pronto para colar/usar,
//! sem executar agentes nem chamar modelos.

/// Agrupamento exibido na lista lateral de modelos.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SwarmTemplateGroup {
    /// Fluxos nativos de `/swarm`.
    Swarm,
    /// Outros padrões multiagente (`/boost`, `/teamwork`, `@subagent`).
    MultiAgent,
}

/// Os 7 tipos oficiais de prompt multiagente.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SwarmTemplateId {
    SwarmParallelImpl,
    SwarmCrossModel,
    SwarmInvestigation,
    SwarmTestRepair,
    Boost,
    Teamwork,
    Subagents,
}

impl SwarmTemplateId {
    pub const ALL: [SwarmTemplateId; 7] = [
        SwarmTemplateId::SwarmParallelImpl,
        SwarmTemplateId::SwarmCrossModel,
        SwarmTemplateId::SwarmInvestigation,
        SwarmTemplateId::SwarmTestRepair,
        SwarmTemplateId::Boost,
        SwarmTemplateId::Teamwork,
        SwarmTemplateId::Subagents,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            SwarmTemplateId::SwarmParallelImpl => "swarm_parallel_impl",
            SwarmTemplateId::SwarmCrossModel => "swarm_cross_model",
            SwarmTemplateId::SwarmInvestigation => "swarm_investigation",
            SwarmTemplateId::SwarmTestRepair => "swarm_test_repair",
            SwarmTemplateId::Boost => "boost",
            SwarmTemplateId::Teamwork => "teamwork",
            SwarmTemplateId::Subagents => "subagents",
        }
    }

    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|item| item.as_str() == id)
    }

    pub fn command(self) -> &'static str {
        match self {
            SwarmTemplateId::SwarmParallelImpl
            | SwarmTemplateId::SwarmCrossModel
            | SwarmTemplateId::SwarmInvestigation
            | SwarmTemplateId::SwarmTestRepair => "/swarm",
            SwarmTemplateId::Boost => "/boost",
            SwarmTemplateId::Teamwork => "/teamwork",
            SwarmTemplateId::Subagents => "@subagent",
        }
    }

    pub fn group(self) -> SwarmTemplateGroup {
        match self {
            SwarmTemplateId::SwarmParallelImpl
            | SwarmTemplateId::SwarmCrossModel
            | SwarmTemplateId::SwarmInvestigation
            | SwarmTemplateId::SwarmTestRepair => SwarmTemplateGroup::Swarm,
            SwarmTemplateId::Boost | SwarmTemplateId::Teamwork | SwarmTemplateId::Subagents => {
                SwarmTemplateGroup::MultiAgent
            }
        }
    }
}

/// Caminho de execução oficial do `/teamwork`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TeamworkPath {
    #[default]
    DistributedCoding,
    IterativeCoding,
    DocumentReview,
    MathProof,
}

impl TeamworkPath {
    pub const ALL: [TeamworkPath; 4] = [
        TeamworkPath::DistributedCoding,
        TeamworkPath::IterativeCoding,
        TeamworkPath::DocumentReview,
        TeamworkPath::MathProof,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            TeamworkPath::DistributedCoding => "distributed_coding",
            TeamworkPath::IterativeCoding => "iterative_coding",
            TeamworkPath::DocumentReview => "document_review",
            TeamworkPath::MathProof => "math_proof",
        }
    }
}

/// Isolamento de workspace para workers que editam código.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum WorkspaceIsolation {
    #[default]
    Shared,
    PerWorkerCopy,
}

/// Especificação estática de um modelo de prompt multiagente.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SwarmPromptSpec {
    pub id: SwarmTemplateId,
    pub group: SwarmTemplateGroup,
    pub command: &'static str,
    pub supports_workspace_isolation: bool,
    pub supports_verifier_model: bool,
    pub supports_teamwork_path: bool,
    pub supports_subagent_target: bool,
    pub read_only: bool,
    pub structure_sections: &'static [&'static str],
}

const SPECS: [SwarmPromptSpec; 7] = [
    SwarmPromptSpec {
        id: SwarmTemplateId::SwarmParallelImpl,
        group: SwarmTemplateGroup::Swarm,
        command: "/swarm",
        supports_workspace_isolation: true,
        supports_verifier_model: false,
        supports_teamwork_path: false,
        supports_subagent_target: false,
        read_only: false,
        structure_sections: &[
            "Goal",
            "Named workers",
            "Workspace",
            "Constraints",
            "Verification",
        ],
    },
    SwarmPromptSpec {
        id: SwarmTemplateId::SwarmCrossModel,
        group: SwarmTemplateGroup::Swarm,
        command: "/swarm",
        supports_workspace_isolation: true,
        supports_verifier_model: true,
        supports_teamwork_path: false,
        supports_subagent_target: false,
        read_only: false,
        structure_sections: &[
            "Goal",
            "Modules",
            "Cross-model verifier",
            "Workspace",
            "Constraints",
            "Verification",
        ],
    },
    SwarmPromptSpec {
        id: SwarmTemplateId::SwarmInvestigation,
        group: SwarmTemplateGroup::Swarm,
        command: "/swarm",
        supports_workspace_isolation: false,
        supports_verifier_model: false,
        supports_teamwork_path: false,
        supports_subagent_target: false,
        read_only: true,
        structure_sections: &[
            "Goal",
            "Hypotheses",
            "Shared board",
            "Constraints",
            "Output",
        ],
    },
    SwarmPromptSpec {
        id: SwarmTemplateId::SwarmTestRepair,
        group: SwarmTemplateGroup::Swarm,
        command: "/swarm",
        supports_workspace_isolation: true,
        supports_verifier_model: false,
        supports_teamwork_path: false,
        supports_subagent_target: false,
        read_only: false,
        structure_sections: &[
            "Goal",
            "Failing packages",
            "Workspace",
            "Constraints",
            "Verification",
        ],
    },
    SwarmPromptSpec {
        id: SwarmTemplateId::Boost,
        group: SwarmTemplateGroup::MultiAgent,
        command: "/boost",
        supports_workspace_isolation: false,
        supports_verifier_model: false,
        supports_teamwork_path: false,
        supports_subagent_target: false,
        read_only: false,
        structure_sections: &[
            "Goal",
            "Focus areas",
            "Iterative pipeline",
            "Constraints",
            "Verification",
        ],
    },
    SwarmPromptSpec {
        id: SwarmTemplateId::Teamwork,
        group: SwarmTemplateGroup::MultiAgent,
        command: "/teamwork",
        supports_workspace_isolation: false,
        supports_verifier_model: false,
        supports_teamwork_path: true,
        supports_subagent_target: false,
        read_only: false,
        structure_sections: &[
            "Goal",
            "Teamwork path",
            "Roles and gates",
            "Scope (what, not how)",
            "Milestones",
            "Constraints",
            "Verification",
        ],
    },
    SwarmPromptSpec {
        id: SwarmTemplateId::Subagents,
        group: SwarmTemplateGroup::MultiAgent,
        command: "@subagent",
        supports_workspace_isolation: false,
        supports_verifier_model: false,
        supports_teamwork_path: false,
        supports_subagent_target: true,
        read_only: false,
        structure_sections: &[
            "Goal",
            "Scope",
            "Constraints",
            "Return format",
            "Verification",
        ],
    },
];

pub fn swarm_template_spec(id: SwarmTemplateId) -> &'static SwarmPromptSpec {
    SPECS
        .iter()
        .find(|spec| spec.id == id)
        .expect("every SwarmTemplateId has a spec")
}

pub fn all_swarm_template_specs() -> &'static [SwarmPromptSpec] {
    &SPECS
}

/// Rascunho editável do Criador de Prompts de Enxame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwarmPromptDraft {
    pub template: SwarmTemplateId,
    pub goal: String,
    pub slices: Vec<String>,
    pub constraints: Vec<String>,
    pub verification: String,
    pub workspace_isolation: WorkspaceIsolation,
    pub verifier_model: String,
    pub teamwork_path: TeamworkPath,
    pub teamwork_done: String,
    pub teamwork_keep: String,
    pub teamwork_check: String,
    pub subagent_target: String,
    pub context_notes: Vec<(String, String)>,
}

impl Default for SwarmPromptDraft {
    fn default() -> Self {
        Self {
            template: SwarmTemplateId::SwarmParallelImpl,
            goal: String::new(),
            slices: Vec::new(),
            constraints: Vec::new(),
            verification: String::new(),
            workspace_isolation: WorkspaceIsolation::Shared,
            verifier_model: String::new(),
            teamwork_path: TeamworkPath::DistributedCoding,
            teamwork_done: String::new(),
            teamwork_keep: String::new(),
            teamwork_check: String::new(),
            subagent_target: "research".to_string(),
            context_notes: Vec::new(),
        }
    }
}

impl SwarmPromptDraft {
    pub fn for_template(template: SwarmTemplateId) -> Self {
        Self {
            template,
            ..Default::default()
        }
    }
}

fn is_pt(lang: &str) -> bool {
    let lower = lang.trim().to_ascii_lowercase();
    lower.is_empty() || lower.starts_with("pt")
}

/// Sanitiza o identificador do subagente: remove `@` duplicados, converte espaços em `-` e descarta caracteres inválidos.
pub fn sanitize_subagent_target(raw: &str) -> String {
    let stripped = raw.trim().trim_start_matches('@');
    let mut out = String::with_capacity(stripped.len());
    let mut pending_dash = false;
    for ch in stripped.chars() {
        if ch.is_whitespace() {
            if !out.is_empty() {
                pending_dash = true;
            }
        } else if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.') {
            if pending_dash && !out.ends_with('-') && ch != '-' {
                out.push('-');
            }
            pending_dash = false;
            out.push(ch);
        }
    }
    let cleaned = out.trim_matches('-');
    if cleaned.is_empty() {
        "research".to_string()
    } else {
        cleaned.to_string()
    }
}

fn non_empty_lines(items: &[String]) -> Vec<&str> {
    items
        .iter()
        .map(|item| item.trim())
        .filter(|item| !item.is_empty())
        .collect()
}

fn push_section(out: &mut String, heading: &str, body: &str) {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return;
    }
    if !out.is_empty() {
        out.push_str("\n\n");
    }
    out.push_str("## ");
    out.push_str(heading);
    out.push('\n');
    out.push_str(trimmed);
}

fn format_bullets(items: &[&str]) -> String {
    items
        .iter()
        .map(|item| format!("- {item}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Renderiza um prompt reutilizável pronto para colar/usar. Nunca executa tarefas nem agentes.
pub fn render_swarm_prompt(draft: &SwarmPromptDraft, lang: &str) -> String {
    let pt = is_pt(lang);
    let spec = swarm_template_spec(draft.template);

    let lead = match draft.template {
        SwarmTemplateId::Subagents => {
            format!("@{}", sanitize_subagent_target(&draft.subagent_target))
        }
        _ => spec.command.to_string(),
    };

    let goal_text = draft.goal.trim();
    let goal = if goal_text.is_empty() {
        if pt {
            "[Descreva o objetivo...]"
        } else {
            "[Describe the goal...]"
        }
    } else {
        goal_text
    };

    let mut out = format!("{lead} {goal}");

    let slices = non_empty_lines(&draft.slices);
    let constraints = non_empty_lines(&draft.constraints);
    let verification = draft.verification.trim();

    match draft.template {
        SwarmTemplateId::SwarmParallelImpl => {
            let workers_body = if slices.is_empty() {
                if pt {
                    "Crie 1 worker nomeado por arquivo/módulo independente, sem edições concorrentes no mesmo arquivo. Cada worker escreve os testes ao lado do próprio código e avisa o @verifier ao concluir."
                } else {
                    "Spawn 1 named worker per independent file/module with no concurrent edits to the same file. Each worker adds tests alongside its code and pings @verifier when done."
                }
                .to_string()
            } else {
                let mut lines: Vec<String> = slices
                    .iter()
                    .enumerate()
                    .map(|(i, s)| {
                        if pt {
                            format!("- `worker-{}`: dono exclusivo de {s} (implementação + testes locais).", i + 1)
                        } else {
                            format!("- `worker-{}`: exclusive owner of {s} (implementation + local tests).", i + 1)
                        }
                    })
                    .collect();
                lines.push(if pt {
                    "- `@verifier`: revisa diffs, confere regressões e executa os testes integrados.".to_string()
                } else {
                    "- `@verifier`: reviews diffs, checks for regressions, and runs the integrated tests.".to_string()
                });
                lines.join("\n")
            };
            push_section(
                &mut out,
                if pt {
                    "Workers e donos"
                } else {
                    "Workers and ownership"
                },
                &workers_body,
            );
        }
        SwarmTemplateId::SwarmCrossModel => {
            let modules_body = if slices.is_empty() {
                if pt {
                    "Divida o trabalho em módulos separados com um worker nomeado por módulo, sem edições concorrentes no mesmo arquivo."
                } else {
                    "Split the work into separate modules with one named worker per module and no concurrent edits to the same file."
                }
                .to_string()
            } else {
                slices
                    .iter()
                    .enumerate()
                    .map(|(i, s)| {
                        if pt {
                            format!("- `worker-{}`: responsável por {s}.", i + 1)
                        } else {
                            format!("- `worker-{}`: owns {s}.", i + 1)
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            push_section(
                &mut out,
                if pt { "Módulos" } else { "Modules" },
                &modules_body,
            );

            let verifier_model = draft.verifier_model.trim();
            let verifier_body = if verifier_model.is_empty() {
                if pt {
                    "Use `@verifier` em um modelo diferente dos workers para auditar diffs, race conditions, regressões e integridade dos testes antes de concluir."
                } else {
                    "Run `@verifier` on a different model than the workers to audit diffs, race conditions, regressions, and test integrity before finishing."
                }
                .to_string()
            } else if pt {
                format!(
                    "Use `@verifier` no modelo `{verifier_model}` para auditar diffs, race conditions, regressões e integridade dos testes antes de concluir."
                )
            } else {
                format!(
                    "Run `@verifier` on model `{verifier_model}` to audit diffs, race conditions, regressions, and test integrity before finishing."
                )
            };
            push_section(
                &mut out,
                if pt {
                    "Verificação entre modelos"
                } else {
                    "Cross-model verification"
                },
                &verifier_body,
            );
        }
        SwarmTemplateId::SwarmInvestigation => {
            let hyp_body = if slices.is_empty() {
                if pt {
                    "Crie workers somente leitura investigando hipóteses ou áreas separadas em paralelo. Cada worker posta evidências (arquivo:linha, logs, reproduções) no board compartilhado."
                } else {
                    "Spawn read-only workers investigating separate hypotheses or areas in parallel. Each worker posts evidence (file:line, logs, reproductions) to the shared board."
                }
                .to_string()
            } else {
                format_bullets(&slices)
            };
            push_section(
                &mut out,
                if pt {
                    "Hipóteses e áreas"
                } else {
                    "Hypotheses and areas"
                },
                &hyp_body,
            );
            push_section(
                &mut out,
                if pt {
                    "Board compartilhado e síntese"
                } else {
                    "Shared board and synthesis"
                },
                if pt {
                    "Cruze as descobertas no board compartilhado, descarte hipóteses refutadas e consolide um ranking de causas raiz com evidências e correções recomendadas."
                } else {
                    "Cross-check findings on the shared board, eliminate disproven hypotheses, and consolidate a ranked list of root causes with evidence and recommended fixes."
                },
            );
        }
        SwarmTemplateId::SwarmTestRepair => {
            let pkg_body = if slices.is_empty() {
                if pt {
                    "Execute a suíte completa, agrupe as falhas por pacote e atribua 1 worker nomeado por pacote quebrado. Ao terminar, acorde `@verifier` para reexecutar a suíte inteira."
                } else {
                    "Run the full test suite, group failures by package, and assign 1 named worker per failing package. Once done, wake `@verifier` to re-run the entire suite."
                }
                .to_string()
            } else {
                let mut lines: Vec<String> = slices
                    .iter()
                    .enumerate()
                    .map(|(i, s)| {
                        if pt {
                            format!("- `fix-{}`: corrige falhas em {s}.", i + 1)
                        } else {
                            format!("- `fix-{}`: repairs failures in {s}.", i + 1)
                        }
                    })
                    .collect();
                lines.push(if pt {
                    "- `@verifier`: reexecuta a suíte completa e confirma que nenhuma asserção foi enfraquecida.".to_string()
                } else {
                    "- `@verifier`: re-runs the full suite and confirms no assertions were weakened.".to_string()
                });
                lines.join("\n")
            };
            push_section(
                &mut out,
                if pt {
                    "Pacotes com falha"
                } else {
                    "Failing packages"
                },
                &pkg_body,
            );
        }
        SwarmTemplateId::Boost => {
            if !slices.is_empty() {
                push_section(
                    &mut out,
                    if pt {
                        "Áreas críticas / hipóteses"
                    } else {
                        "Focus areas / hypotheses"
                    },
                    &format_bullets(&slices),
                );
            }
            push_section(
                &mut out,
                if pt {
                    "Pipeline iterativo"
                } else {
                    "Iterative pipeline"
                },
                if pt {
                    "1. Implementação ou investigação inicial com análise de causa raiz.\n2. Rodadas de desafio e melhoria tentando quebrar a tentativa anterior (casos de borda, race conditions, invariantes).\n3. Verificação independente pelo orquestrador antes de encerrar."
                } else {
                    "1. Initial implementation or investigation grounded in root-cause analysis.\n2. Challenge and refinement rounds actively trying to break the prior attempt (edge cases, race conditions, invariants).\n3. Independent verification by the orchestrator before finishing."
                },
            );
        }
        SwarmTemplateId::Teamwork => {
            let path_desc = match draft.teamwork_path {
                TeamworkPath::DistributedCoding => {
                    if pt {
                        "Distributed coding — projeto multi-marco com workers paralelos coordenados."
                    } else {
                        "Distributed coding — multi-milestone project with coordinated parallel workers."
                    }
                }
                TeamworkPath::IterativeCoding => {
                    if pt {
                        "Iterative coding (\"keep it small\") — entregas curtas e iterativas em escopo enxuto."
                    } else {
                        "Iterative coding (\"keep it small\") — short iterative deliveries within a tight scope."
                    }
                }
                TeamworkPath::DocumentReview => {
                    if pt {
                        "Document review — revisão estruturada de documentos/especificações com auditoria."
                    } else {
                        "Document review — structured document/spec review with independent auditing."
                    }
                }
                TeamworkPath::MathProof => {
                    if pt {
                        "Math proof — desenvolvimento e verificação rigorosa de prova matemática."
                    } else {
                        "Math proof — rigorous derivation and verification of a mathematical proof."
                    }
                }
            };
            push_section(
                &mut out,
                if pt {
                    "Caminho do Teamwork"
                } else {
                    "Teamwork path"
                },
                path_desc,
            );
            let roles_body = match draft.teamwork_path {
                TeamworkPath::IterativeCoding => {
                    if pt {
                        "Sem decomposição em múltiplos marcos: avance em ciclos curtos e iterativos mantendo o escopo enxuto, com revisão adversarial antes de encerrar."
                    } else {
                        "No upfront multi-milestone decomposition: work in short iterative cycles within a tight scope, with adversarial review before finishing."
                    }
                }
                TeamworkPath::DocumentReview => {
                    if pt {
                        "Sentinel, Explorers e revisores analisam o documento/especificação; Critic, Challenger, Auditor e Success Auditor validam rigor, lacunas e consistência antes da aprovação."
                    } else {
                        "Sentinel, Explorers, and reviewers analyze the document/spec; Critic, Challenger, Auditor, and Success Auditor validate rigor, gaps, and consistency before approval."
                    }
                }
                TeamworkPath::MathProof => {
                    if pt {
                        "Sentinel e provadores desenvolvem os lemas e passos da demonstração; Critic, Challenger, Auditor e Success Auditor verificam cada passo de forma adversarial."
                    } else {
                        "Sentinel and provers develop the lemmas and proof steps; Critic, Challenger, Auditor, and Success Auditor verify each step adversarially."
                    }
                }
                TeamworkPath::DistributedCoding => {
                    if pt {
                        "Sentinel, Project Orchestrator, Explorers e Workers executam os marcos; Critic, Challenger, Auditor e Success Auditor revisam de forma adversarial antes de cada avanço."
                    } else {
                        "Sentinel, Project Orchestrator, Explorers, and Workers execute milestones; Critic, Challenger, Auditor, and Success Auditor run adversarial gates before each advance."
                    }
                }
            };
            push_section(
                &mut out,
                if pt {
                    "Papéis e portões adversariais"
                } else {
                    "Roles and adversarial gates"
                },
                roles_body,
            );

            let done = draft.teamwork_done.trim();
            let keep = draft.teamwork_keep.trim();
            let check = draft.teamwork_check.trim();
            let mut scope_lines = Vec::new();
            if !done.is_empty() {
                scope_lines.push(if pt {
                    format!("- Pronto quando: {done}")
                } else {
                    format!("- Done when: {done}")
                });
            }
            if !keep.is_empty() {
                scope_lines.push(if pt {
                    format!("- Manter / não mudar: {keep}")
                } else {
                    format!("- Keep / do not change: {keep}")
                });
            }
            if !check.is_empty() {
                scope_lines.push(if pt {
                    format!("- Como verificar: {check}")
                } else {
                    format!("- How to check: {check}")
                });
            }
            if scope_lines.is_empty() {
                scope_lines.push(if pt {
                    "Defina o quê entregar (não prescreva o como): pergunte apenas decisões bloqueantes antes de iniciar os marcos.".to_string()
                } else {
                    "Specify what to deliver (not how to implement it): interview only for blocking decisions before starting milestones.".to_string()
                });
            }
            push_section(
                &mut out,
                if pt {
                    "Escopo (o quê, não o como)"
                } else {
                    "Scope (what, not how)"
                },
                &scope_lines.join("\n"),
            );
            if !slices.is_empty() {
                let slices_heading = if draft.teamwork_path == TeamworkPath::IterativeCoding {
                    if pt {
                        "Passos iterativos"
                    } else {
                        "Iterative steps"
                    }
                } else if pt {
                    "Marcos"
                } else {
                    "Milestones"
                };
                push_section(&mut out, slices_heading, &format_bullets(&slices));
            }
        }
        SwarmTemplateId::Subagents => {
            if !slices.is_empty() {
                push_section(
                    &mut out,
                    if pt {
                        "Escopo da delegação"
                    } else {
                        "Delegation scope"
                    },
                    &format_bullets(&slices),
                );
            }
            push_section(
                &mut out,
                if pt {
                    "Contexto isolado e retorno"
                } else {
                    "Isolated context and return format"
                },
                if pt {
                    "Execute esta tarefa autocontida em segundo plano com contexto isolado e retorne um relatório objetivo com evidências (caminhos, trechos relevantes, conclusões e próximos passos) ao agente principal."
                } else {
                    "Execute this self-contained task in the background with isolated context and return a concise report with evidence (paths, relevant excerpts, conclusions, and next steps) to the main agent."
                },
            );
        }
    }

    if spec.supports_workspace_isolation {
        let ws = match draft.workspace_isolation {
            WorkspaceIsolation::Shared => {
                if pt {
                    "Workspace compartilhado (padrão do `/swarm`): cada worker edita apenas os arquivos atribuídos, sem sobreposição."
                } else {
                    "Shared workspace (default for `/swarm`): each worker edits only its assigned files with no overlap."
                }
            }
            WorkspaceIsolation::PerWorkerCopy => {
                if pt {
                    "Cópias de trabalho isoladas por worker (worktree/branch separada). Integre os diffs apenas após verificação."
                } else {
                    "Isolated per-worker working copies (separate worktree/branch). Integrate diffs only after verification."
                }
            }
        };
        push_section(&mut out, "Workspace", ws);
    }

    let mut constraint_lines: Vec<String> = constraints.iter().map(|s| format!("- {s}")).collect();
    if spec.read_only {
        constraint_lines.insert(
            0,
            if pt {
                "- Somente leitura: não modifique nenhum arquivo do repositório.".to_string()
            } else {
                "- Read-only: do not modify any repository files.".to_string()
            },
        );
    }
    if draft.template == SwarmTemplateId::SwarmTestRepair {
        constraint_lines.insert(
            0,
            if pt {
                "- Não remova, ignore nem enfraqueça asserções para fazer testes passarem."
                    .to_string()
            } else {
                "- Do not delete, skip, or weaken assertions to make tests pass.".to_string()
            },
        );
    }
    if !constraint_lines.is_empty() {
        push_section(
            &mut out,
            if pt { "Restrições" } else { "Constraints" },
            &constraint_lines.join("\n"),
        );
    }

    let default_verify = match draft.template {
        SwarmTemplateId::SwarmInvestigation => {
            if pt {
                "Confirme que cada causa raiz apontada tem evidência direta (arquivo:linha ou reprodução) e que nenhum arquivo foi alterado."
            } else {
                "Confirm each reported root cause cites direct evidence (file:line or reproduction) and that no files were modified."
            }
        }
        SwarmTemplateId::SwarmTestRepair => {
            if pt {
                "Reexecute a suíte completa de testes via `@verifier` e reporte o resultado final de todos os pacotes."
            } else {
                "Re-run the full test suite via `@verifier` and report the final outcome across all packages."
            }
        }
        _ => {
            if pt {
                "Execute os testes e validações relevantes e reporte exatamente os comandos rodados e seus resultados."
            } else {
                "Run the relevant tests and checks and report the exact commands executed and their results."
            }
        }
    };
    push_section(
        &mut out,
        if pt { "Verificação" } else { "Verification" },
        if verification.is_empty() {
            default_verify
        } else {
            verification
        },
    );

    if !draft.context_notes.is_empty() {
        let notes = draft
            .context_notes
            .iter()
            .filter_map(|(label, body)| {
                let b = body.trim();
                if b.is_empty() {
                    return None;
                }
                let l = label.trim();
                if l.is_empty() {
                    Some(format!("- {b}"))
                } else {
                    Some(format!("### {l}\n{b}"))
                }
            })
            .collect::<Vec<_>>()
            .join("\n\n");
        if !notes.is_empty() {
            push_section(
                &mut out,
                if pt {
                    "Contexto de referência"
                } else {
                    "Reference context"
                },
                &notes,
            );
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn specs_cover_exactly_seven_official_templates_without_debate() {
        let specs = all_swarm_template_specs();
        assert_eq!(specs.len(), 7);
        assert_eq!(SwarmTemplateId::ALL.len(), 7);
        for id in SwarmTemplateId::ALL {
            assert_ne!(id.as_str(), "debate");
            let spec = swarm_template_spec(id);
            assert_eq!(spec.id, id);
            assert_eq!(spec.command, id.command());
            assert_eq!(spec.group, id.group());
            assert_eq!(SwarmTemplateId::parse(id.as_str()), Some(id));
            assert!(!spec.structure_sections.is_empty());
        }
        assert!(
            swarm_template_spec(SwarmTemplateId::SwarmParallelImpl).supports_workspace_isolation
        );
        assert!(swarm_template_spec(SwarmTemplateId::SwarmCrossModel).supports_workspace_isolation);
        assert!(swarm_template_spec(SwarmTemplateId::SwarmTestRepair).supports_workspace_isolation);
        assert!(
            !swarm_template_spec(SwarmTemplateId::SwarmInvestigation).supports_workspace_isolation
        );
        assert!(swarm_template_spec(SwarmTemplateId::SwarmCrossModel).supports_verifier_model);
        assert!(swarm_template_spec(SwarmTemplateId::Teamwork).supports_teamwork_path);
        assert!(swarm_template_spec(SwarmTemplateId::Subagents).supports_subagent_target);
        assert!(swarm_template_spec(SwarmTemplateId::SwarmInvestigation).read_only);
    }

    #[test]
    fn renders_all_templates_in_pt_and_en() {
        for id in SwarmTemplateId::ALL {
            let mut draft = SwarmPromptDraft::for_template(id);
            draft.goal = "Refactor auth flow".to_string();
            draft.slices = vec!["src/auth.rs".to_string(), "src/session.rs".to_string()];
            draft.constraints = vec!["No new deps".to_string()];

            let pt = render_swarm_prompt(&draft, "pt-BR");
            let en = render_swarm_prompt(&draft, "en");
            let expected_lead = if id == SwarmTemplateId::Subagents {
                "@research"
            } else {
                id.command()
            };
            assert!(pt.starts_with(expected_lead), "pt {id:?}: {pt}");
            assert!(en.starts_with(expected_lead), "en {id:?}: {en}");
            assert!(pt.contains("Refactor auth flow"));
            assert!(en.contains("Refactor auth flow"));
            assert!(pt.contains("Restrições"));
            assert!(en.contains("Constraints"));
            assert!(pt.contains("Verificação"));
            assert!(en.contains("Verification"));
        }
    }

    #[test]
    fn empty_goal_uses_localized_placeholder() {
        let draft = SwarmPromptDraft::for_template(SwarmTemplateId::Boost);
        let pt = render_swarm_prompt(&draft, "pt-BR");
        let en = render_swarm_prompt(&draft, "en");
        assert!(pt.starts_with("/boost [Descreva o objetivo...]"));
        assert!(en.starts_with("/boost [Describe the goal...]"));
    }

    #[test]
    fn sanitizes_subagent_target() {
        assert_eq!(
            sanitize_subagent_target("  @@browser agent!  "),
            "browser-agent"
        );
        assert_eq!(sanitize_subagent_target("   "), "research");
        assert_eq!(sanitize_subagent_target("custom-qa_1.0"), "custom-qa_1.0");

        let mut draft = SwarmPromptDraft::for_template(SwarmTemplateId::Subagents);
        draft.subagent_target = "@@browser".to_string();
        draft.goal = "Check login flow".to_string();
        assert!(render_swarm_prompt(&draft, "en").starts_with("@browser Check login flow"));
    }

    #[test]
    fn supports_per_worker_copy_and_verifier_model() {
        let mut draft = SwarmPromptDraft::for_template(SwarmTemplateId::SwarmCrossModel);
        draft.goal = "Add cache layer".to_string();
        draft.workspace_isolation = WorkspaceIsolation::PerWorkerCopy;
        draft.verifier_model = "claude-opus".to_string();
        let pt = render_swarm_prompt(&draft, "pt-BR");
        let en = render_swarm_prompt(&draft, "en");
        assert!(pt.contains("Cópias de trabalho isoladas"));
        assert!(en.contains("Isolated per-worker working copies"));
        assert!(pt.contains("claude-opus"));
        assert!(en.contains("claude-opus"));
    }

    #[test]
    fn renders_all_teamwork_paths_and_scope() {
        let expected_en = [
            (TeamworkPath::DistributedCoding, "Distributed coding"),
            (TeamworkPath::IterativeCoding, "keep it small"),
            (TeamworkPath::DocumentReview, "Document review"),
            (TeamworkPath::MathProof, "Math proof"),
        ];
        for (path, marker) in expected_en {
            let mut draft = SwarmPromptDraft::for_template(SwarmTemplateId::Teamwork);
            draft.goal = "Deliver milestone set".to_string();
            draft.teamwork_path = path;
            draft.teamwork_done = "All gates approved".to_string();
            draft.teamwork_keep = "Public API unchanged".to_string();
            draft.teamwork_check = "cargo test --workspace".to_string();
            let rendered = render_swarm_prompt(&draft, "en");
            assert!(rendered.starts_with("/teamwork "));
            assert!(rendered.contains(marker), "missing {marker} in {rendered}");
            if path == TeamworkPath::IterativeCoding {
                assert!(rendered.contains("No upfront multi-milestone decomposition"));
            } else {
                assert!(rendered.contains("Sentinel"));
                assert!(rendered.contains("Success Auditor"));
            }
            assert!(rendered.contains("All gates approved"));
            assert!(rendered.contains("Public API unchanged"));
            assert!(rendered.contains("cargo test --workspace"));
        }
    }
}
