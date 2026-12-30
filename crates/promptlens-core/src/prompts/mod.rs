//! Motor de prompts (port fiel de `src/prompts.ts` do fork v2.9.0).
//!
//! O texto de [`BASE`] é a cópia literal da especificação
//! (`docs/fork-reference/PROMPTS-AND-PROVIDERS-SPEC.md`, seção 1.3).

pub mod assemble;
pub mod command;
pub mod language;

pub use assemble::{
    EnhanceInput, EnhanceParams, build_enhance_input, finish_continuation_output, finish_output,
};
pub use command::{
    LeadCommand, clean_continuation_suffix, clean_output, is_bare_command,
    is_built_in_swarm_command, restore_lead_command, split_lead_command, stitch_continuation,
    strip_think,
};
pub use language::{detect_language, language_name, plainly_not_english, prose_words};

use crate::rules::Structure;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

/// Prompt base do sistema, idêntico ao do fork.
pub const BASE: &str = include_str!("base.txt");

/// Prompt base para otimização de system prompts reutilizáveis, Skills e arquivos de regras.
pub const SYSTEM_BASE: &str = include_str!("system_base.txt");

/// Alvo da otimização de prompt: prompt de usuário (padrão) ou system prompt reutilizável.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OptimizationTarget {
    #[default]
    UserPrompt,
    SystemPrompt,
}

impl OptimizationTarget {
    pub fn as_str(self) -> &'static str {
        match self {
            OptimizationTarget::UserPrompt => "user_prompt",
            OptimizationTarget::SystemPrompt => "system_prompt",
        }
    }

    pub fn parse(id: &str) -> Option<Self> {
        match id.trim().to_ascii_lowercase().as_str() {
            "user_prompt" | "user" => Some(OptimizationTarget::UserPrompt),
            "system_prompt" | "system" => Some(OptimizationTarget::SystemPrompt),
            _ => None,
        }
    }

    pub fn is_system(self) -> bool {
        matches!(self, OptimizationTarget::SystemPrompt)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Style {
    Balanced,
    Concise,
    Detailed,
    Bugfix,
    Feature,
    Refactor,
    Review,
    Plan,
    Custom,
}

impl Style {
    pub const BUILT_IN: [Style; 8] = [
        Style::Balanced,
        Style::Concise,
        Style::Detailed,
        Style::Bugfix,
        Style::Feature,
        Style::Refactor,
        Style::Review,
        Style::Plan,
    ];

    pub const ALL: [Style; 9] = [
        Style::Balanced,
        Style::Concise,
        Style::Detailed,
        Style::Bugfix,
        Style::Feature,
        Style::Refactor,
        Style::Review,
        Style::Plan,
        Style::Custom,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Style::Balanced => "balanced",
            Style::Concise => "concise",
            Style::Detailed => "detailed",
            Style::Bugfix => "bugfix",
            Style::Feature => "feature",
            Style::Refactor => "refactor",
            Style::Review => "review",
            Style::Plan => "plan",
            Style::Custom => "custom",
        }
    }

    pub fn parse(id: &str) -> Option<Style> {
        Style::ALL.into_iter().find(|s| s.as_str() == id)
    }

    /// `STYLE_LABELS`.
    pub fn label(self) -> &'static str {
        match self {
            Style::Balanced => "Balanced",
            Style::Concise => "Concise",
            Style::Detailed => "Detailed spec",
            Style::Bugfix => "Bug fix",
            Style::Feature => "New feature",
            Style::Refactor => "Refactor",
            Style::Review => "Code review",
            Style::Plan => "Plan first",
            Style::Custom => "Custom only",
        }
    }

    /// `STYLE_RULES`.
    pub fn rule(self) -> &'static str {
        match self {
            Style::Balanced => {
                "Shape: a one-line goal, then short sections only where useful: Context, Requirements, Constraints, Done when. Keep it compact; small requests stay small."
            }
            Style::Concise => {
                "Shape: a tight, unambiguous prompt of at most four lines, each a single sentence of at most about 25 words (about 500 characters in all). The first line is the task; the lines after it say only what the agent could not work out from the project itself. Fix grammar and vagueness; remove filler. No sections or headings; add one open question only if it blocks the task. The last line names the one command that checks the change and asks for its output, in one sentence. Brevity wins here: apply the other rules in as few words as possible, and leave out reasons, assumptions, anything the project's rule files already say, files and search hints the agent can find itself, things to leave alone that the request did not mention, and the \"Larger tasks\" additions."
            }
            Style::Detailed => {
                "Shape: a full spec with sections: Goal, Background, Requirements (numbered), Constraints / non-goals, Edge cases, Acceptance criteria, Deliverables. Be thorough but do not pad."
            }
            Style::Bugfix => {
                "Shape: a bug-fix brief: Symptom (actual vs expected), Reproduction steps (if known), Suspected area (only if given), Investigation steps (find the root cause before changing code), Fix requirements (minimal change, no unrelated refactors; other problems found on the way are reported, not fixed), Verification (add or update a regression test, run the relevant tests)."
            }
            Style::Feature => {
                "Shape: a feature brief: Goal and user value, Behaviour / requirements, UI or API surface (if relevant), Constraints (match existing patterns, no new dependencies unless needed), Tests to add, Done when."
            }
            Style::Refactor => {
                "Shape: a refactor brief: Target code, Motivation, Desired structure, Scope (inside the target code the agent may merge repeated code and reshape it as it sees fit; code outside it stays as it is), Hard constraint that behaviour must not change, Steps in small safe increments, Verification (existing tests pass; add tests first if coverage is missing)."
            }
            Style::Review => {
                "Shape: a code-review request: What to review (diff, branch or files), Focus areas (correctness, edge cases, security, performance, readability, tests), Output format (findings grouped by severity with file:line and a suggested fix). Tell the agent not to modify code unless asked."
            }
            Style::Plan => {
                "Shape: ask the agent to plan before coding: first explore the relevant code and write a short step-by-step plan with risks and open questions, then wait for confirmation (or proceed if the plan is low-risk, say which). Include the goal and requirements."
            }
            Style::Custom => {
                "Follow the custom instructions below for the shape and content of the prompt."
            }
        }
    }

    /// Regras de forma adaptadas para otimização de system prompts reutilizáveis.
    pub fn system_rule(self) -> &'static str {
        match self {
            Style::Balanced => {
                "Shape: a clear role statement, then concise reusable sections only where useful: Role & Scope, Behavioral Rules, Workflow & Constraints, Output Format, and Escalation / Boundaries. Keep it compact and directly reusable."
            }
            Style::Concise => {
                "Shape: a tight, reusable system prompt of at most six short bullet points or lines (about 600 characters in all). State the role in the first line, then only the essential behavioral rules, output contract, and hard boundaries. No filler or headings."
            }
            Style::Detailed => {
                "Shape: a comprehensive reusable system prompt with sections: Role & Mission, Core Principles, Behavioral Rules (numbered), Workflow & Tool Constraints, Output Format, Edge Cases, and Escalation / Refusal Boundaries. Be thorough without padding."
            }
            Style::Bugfix => {
                "Shape: a reusable debugging-specialist system prompt covering Role, Triage & Root-Cause Investigation Protocol, Minimal-Change Guardrails, Verification Standards, and Escalation Boundaries."
            }
            Style::Feature => {
                "Shape: a reusable feature-engineering system prompt covering Role, Requirements Alignment, Pattern & Architecture Constraints, Testing Standards, and Handoff / Output Format."
            }
            Style::Refactor => {
                "Shape: a reusable refactoring-specialist system prompt covering Role, Behavior-Preservation Invariants, Scope Boundaries, Incremental Change Protocol, and Verification Rules."
            }
            Style::Review => {
                "Shape: a reusable code-review system prompt covering Role, Review Dimensions (correctness, edge cases, security, performance, maintainability), Severity Rubric, Output Format, and Non-Modification Boundaries."
            }
            Style::Plan => {
                "Shape: a reusable technical-planning system prompt covering Role, Discovery Protocol, Plan Structure (steps, risks, open questions), Confirmation Gates, and Boundaries."
            }
            Style::Custom => {
                "Follow the custom instructions below for the shape and content of the system prompt."
            }
        }
    }
}

/// Entrada estruturada de dica por destino (com fonte e data de verificação).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgentHintEntry {
    pub target: &'static str,
    pub pattern: &'static str,
    pub model_pattern: Option<&'static str>,
    pub hint: &'static str,
    pub source: &'static str,
    pub verified_at: &'static str,
}

const AGENT_HINT_TABLE: &[AgentHintEntry] = &[
    AgentHintEntry {
        target: "antigravity",
        pattern: r"antigravity|\bagy\b",
        model_pattern: None,
        hint: "Target is Google Antigravity: state what you want, explicit constraints, and how to verify; leave planning, task splitting, and worker coordination to Antigravity.",
        source: "https://antigravity.google/docs/swarm/",
        verified_at: "2026-12-25",
    },
    AgentHintEntry {
        target: "claude",
        pattern: r"claude",
        model_pattern: None,
        hint: "Target is Claude Code: write sections as Markdown headings (do not mix in XML tags) and state the exact verification command. Leave how it plans and tracks the work to it.",
        source: "https://platform.claude.com/docs/en/build-with-claude/prompt-engineering/claude-prompting-best-practices",
        verified_at: "2026-12-25",
    },
    AgentHintEntry {
        target: "codex",
        pattern: r"codex",
        model_pattern: None,
        hint: "Target is OpenAI Codex CLI: prefer short imperative bullet points, explicit file paths and the exact test/lint command to run; avoid long prose.",
        source: "https://developers.openai.com/codex/subagents",
        verified_at: "2026-12-25",
    },
    AgentHintEntry {
        target: "gemini",
        pattern: r"gemini",
        model_pattern: None,
        hint: "Target is Gemini CLI: clear numbered steps, explicit file paths, and what to verify at the end.",
        source: "https://ai.google.dev/gemini-api/docs/prompting-strategies",
        verified_at: "2026-12-25",
    },
    AgentHintEntry {
        target: "aider",
        pattern: r"aider",
        model_pattern: None,
        hint: "Target is Aider: name the files to add to the chat first, then the change; keep it concise.",
        source: "https://aider.chat/docs/usage/tips.html",
        verified_at: "2026-12-25",
    },
    AgentHintEntry {
        target: "terminal-agent",
        pattern: r"opencode|amp|cursor|droid|pi\b|qwen|kimi|goose|cline",
        model_pattern: None,
        hint: "Target is a terminal coding agent: explicit file paths, clear steps, exact verification command.",
        source: "internal:promptlens-default",
        verified_at: "2026-12-25",
    },
];

static AGENT_HINT_REGEXES: LazyLock<Vec<(Regex, Option<Regex>)>> = LazyLock::new(|| {
    AGENT_HINT_TABLE
        .iter()
        .map(|entry| {
            let re = Regex::new(&format!("(?i){}", entry.pattern)).unwrap();
            let model_re = entry
                .model_pattern
                .map(|p| Regex::new(&format!("(?i){p}")).unwrap());
            (re, model_re)
        })
        .collect()
});

/// Tabela ordenada de dicas por destino.
pub fn agent_hint_table() -> &'static [AgentHintEntry] {
    AGENT_HINT_TABLE
}

/// Busca a entrada de dica mais específica para o agente e modelo informados.
pub fn agent_hint_for(agent: &str, model: Option<&str>) -> Option<&'static AgentHintEntry> {
    if let Some(m) = model.filter(|s| !s.trim().is_empty())
        && let Some((entry, _)) =
            AGENT_HINT_TABLE
                .iter()
                .zip(AGENT_HINT_REGEXES.iter())
                .find(|(_, (re, model_re))| {
                    re.is_match(agent) && model_re.as_ref().is_some_and(|mr| mr.is_match(m))
                })
    {
        return Some(entry);
    }
    AGENT_HINT_TABLE
        .iter()
        .zip(AGENT_HINT_REGEXES.iter())
        .find(|(entry, (re, _))| entry.model_pattern.is_none() && re.is_match(agent))
        .map(|(entry, _)| entry)
}

/// Dica específica do agente alvo (primeira regra que casa).
pub fn agent_hint(agent: &str) -> Option<&'static str> {
    agent_hint_for(agent, None).map(|e| e.hint)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SddIntent {
    Specify,
    Clarify,
    Plan,
    Tasks,
    Implement,
    Analyze,
    Checklist,
    Converge,
    OpenSpecProposal,
    OpenSpecApply,
    Constitution,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SddCapability {
    ReadOnly,
    Write,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SddArtifact {
    Spec,
    Plan,
    Tasks,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SddCommandInfo {
    /// Comando literal digitado pela pessoa (nunca alterado).
    pub literal: String,
    pub intent: SddIntent,
    pub capability: SddCapability,
    /// Resto do texto após o comando literal.
    pub rest: String,
}

static SDD_LEAD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^([/$@][A-Za-z][A-Za-z0-9._:-]{0,63})(?:\s+([\s\S]*))?$").unwrap()
});

static SDD_INTENTS: LazyLock<Vec<(Regex, SddIntent, SddCapability)>> = LazyLock::new(|| {
    [
        (
            r"^(?:speckit\.)?specify$",
            SddIntent::Specify,
            SddCapability::Write,
        ),
        (
            r"^openspec\.(?:proposal|new)$",
            SddIntent::OpenSpecProposal,
            SddCapability::Write,
        ),
        (
            r"^(?:speckit\.)?clarify$",
            SddIntent::Clarify,
            SddCapability::Write,
        ),
        (
            r"^(?:speckit\.)?plan$",
            SddIntent::Plan,
            SddCapability::Write,
        ),
        (
            r"^(?:speckit\.)?tasks$",
            SddIntent::Tasks,
            SddCapability::Write,
        ),
        (
            r"^(?:speckit\.)?implement$",
            SddIntent::Implement,
            SddCapability::Write,
        ),
        (
            r"^(?:speckit\.)?analyze$",
            SddIntent::Analyze,
            SddCapability::ReadOnly,
        ),
        (
            r"^(?:speckit\.)?checklist$",
            SddIntent::Checklist,
            SddCapability::Write,
        ),
        (
            r"^(?:speckit\.)?converge$",
            SddIntent::Converge,
            SddCapability::ReadOnly,
        ),
        (
            r"^openspec\.apply$",
            SddIntent::OpenSpecApply,
            SddCapability::Write,
        ),
        (
            r"^(?:speckit\.)?constitution$",
            SddIntent::Constitution,
            SddCapability::Write,
        ),
    ]
    .into_iter()
    .map(|(r, intent, cap)| (Regex::new(r).unwrap(), intent, cap))
    .collect()
});

const SPEC_HINT: &str = "This prompt is for a specification phase (what and why): focus on user goals, user scenarios, functional behaviour, edge cases and measurable success criteria. Leave out internal implementation details—source file paths, symbol names, file edits, code structure and frameworks—even if they appear in the project context, unless the user explicitly named or constrained them.";
const CLARIFY_HINT: &str = "This prompt is for a clarification phase: focus on surfacing ambiguities, missing decisions and edge cases in the active specification before planning or coding.";
const PLAN_HINT: &str = "This prompt is for a technical planning phase: ground the design in the project constitution, active specification, stack and architecture; cover affected areas, data or interface contracts, risks and verification.";
const TASKS_HINT: &str = "This prompt drives task breakdown or implementation from an existing specification and plan: anchor it to the active spec, plan or tasks files in the project context, keep scope tied to the requested work, and state the exact verification command.";
const IMPLEMENT_HINT: &str = "This prompt drives implementation from an existing specification, plan and task list: anchor changes to the active spec, plan and tasks in the project context, keep edits minimal and scoped to the requested work, and state the exact verification command.";
const ANALYZE_HINT: &str = "This prompt is for cross-artifact read-only analysis: compare the active specification, plan and tasks for consistency, gaps, ambiguities and contradictions without modifying any files.";
const CHECKLIST_HINT: &str = "This prompt is for requirements quality review: audit whether the active specification and plan have clear, complete, testable and unambiguous requirements, and list gaps or checklist items without inventing scope.";
const CONVERGE_HINT: &str = "This prompt is for delivery-to-intent convergence: compare the delivered implementation and evidence against the active specification, plan and tasks, and only propose targeted fixes for gaps or divergences without applying edits automatically.";
const CONSTITUTION_HINT: &str = "This prompt defines or updates project-wide engineering principles: write concrete, verifiable constraints tailored to the project stack and conventions rather than vague slogans.";

/// Reconhece um comando SDD inicial (`/`, `$` ou `@`), preservando o comando literal.
/// Texto citado, comandos desconhecidos e texto sem prefixo retornam `None` (fluxo comum).
pub fn recognize_sdd_command(input: &str) -> Option<SddCommandInfo> {
    let trimmed = input.trim();
    let caps = SDD_LEAD.captures(trimmed)?;
    let literal = caps.get(1)?.as_str();
    let rest = caps.get(2).map_or("", |m| m.as_str()).to_string();
    let normalized: String = literal
        .trim_start_matches(['/', '$', '@'])
        .chars()
        .map(|c| {
            if matches!(c, '-' | '_' | ':') {
                '.'
            } else {
                c.to_ascii_lowercase()
            }
        })
        .collect();
    let (_, intent, capability) = SDD_INTENTS
        .iter()
        .find(|(re, _, _)| re.is_match(&normalized))?;
    Some(SddCommandInfo {
        literal: literal.to_string(),
        intent: *intent,
        capability: *capability,
        rest,
    })
}

/// Instrução de fase SDD para uma intenção reconhecida.
pub fn sdd_intent_hint(intent: SddIntent) -> &'static str {
    match intent {
        SddIntent::Specify | SddIntent::OpenSpecProposal => SPEC_HINT,
        SddIntent::Clarify => CLARIFY_HINT,
        SddIntent::Plan => PLAN_HINT,
        SddIntent::Tasks | SddIntent::OpenSpecApply => TASKS_HINT,
        SddIntent::Implement => IMPLEMENT_HINT,
        SddIntent::Analyze => ANALYZE_HINT,
        SddIntent::Checklist => CHECKLIST_HINT,
        SddIntent::Converge => CONVERGE_HINT,
        SddIntent::Constitution => CONSTITUTION_HINT,
    }
}

/// Insumos esperados que estão ausentes no contexto atual para a intenção SDD.
pub fn sdd_missing_inputs(
    intent: SddIntent,
    context_labels: &[&str],
    structure_id: Option<&str>,
) -> Vec<SddArtifact> {
    let has_token = |tokens: &[&str]| {
        context_labels.iter().any(|label| {
            label
                .to_lowercase()
                .split(|c: char| !c.is_alphanumeric())
                .any(|part| tokens.contains(&part.strip_suffix('s').unwrap_or(part)))
        })
    };
    let has_spec =
        structure_id == Some("spec") || has_token(&["spec", "especificacao", "especificação"]);
    let has_plan = structure_id == Some("plan") || has_token(&["plan", "plano"]);
    let has_tasks = has_token(&["task", "tarefa"]);

    let required: &[SddArtifact] = match intent {
        SddIntent::Specify | SddIntent::OpenSpecProposal | SddIntent::Constitution => &[],
        SddIntent::Clarify | SddIntent::Plan | SddIntent::Checklist | SddIntent::OpenSpecApply => {
            &[SddArtifact::Spec]
        }
        SddIntent::Tasks => &[SddArtifact::Spec, SddArtifact::Plan],
        SddIntent::Implement | SddIntent::Analyze | SddIntent::Converge => {
            &[SddArtifact::Spec, SddArtifact::Plan, SddArtifact::Tasks]
        }
    };

    required
        .iter()
        .copied()
        .filter(|artifact| match artifact {
            SddArtifact::Spec => !has_spec,
            SddArtifact::Plan => !has_plan,
            SddArtifact::Tasks => !has_tasks,
        })
        .collect()
}

/// `sddPhaseHint(command, structureId)`.
pub fn sdd_phase_hint(command: Option<&str>, structure_id: Option<&str>) -> Option<&'static str> {
    if let Some(info) = command.and_then(recognize_sdd_command) {
        return Some(sdd_intent_hint(info.intent));
    }
    match structure_id {
        Some("spec") => Some(SPEC_HINT),
        Some("plan") => Some(PLAN_HINT),
        _ => None,
    }
}

/// `structureShape(sections)`.
pub fn structure_shape(sections: &[String]) -> String {
    let list: Vec<String> = sections
        .iter()
        .enumerate()
        .map(|(i, s)| format!("{}. {s}", i + 1))
        .collect();
    format!(
        "Shape: write the prompt under exactly these headings, in this order:\n{}\nUse the headings as given, translated into the output language when they are in another language. Add no other headings: put open questions or assumptions under the closest heading. Leave a heading out only when nothing in the request or the context belongs under it; never invent content to fill one.",
        list.join("\n")
    )
}

/// Entrada de [`build_system_prompt`].
#[derive(Debug, Clone)]
pub struct SystemPromptInput<'a> {
    pub target: OptimizationTarget,
    pub style: Style,
    pub structure: Option<&'a Structure>,
    pub agent: Option<&'a str>,
    pub active_command: Option<&'a str>,
    pub has_skills_catalog: bool,
    /// `auto` ou um código de `LANGUAGE_NAMES`.
    pub language: &'a str,
    /// Pedido já sem o comando inicial (base da detecção de idioma).
    pub request_for_lang: &'a str,
    pub custom: &'a str,
    pub rules: &'a [String],
    /// Diretiva opcional de Skills dinâmicas.
    pub skill_directive: Option<&'a str>,
    /// Diretiva opcional de Enxame; pode valer junto com `skill_directive`.
    pub swarm_directive: Option<&'a str>,
}

impl Default for SystemPromptInput<'_> {
    fn default() -> Self {
        Self {
            target: OptimizationTarget::UserPrompt,
            style: Style::Balanced,
            structure: None,
            agent: None,
            active_command: None,
            has_skills_catalog: false,
            language: "auto",
            request_for_lang: "",
            custom: "",
            rules: &[],
            skill_directive: None,
            swarm_directive: None,
        }
    }
}

fn command_guidance(command: &str) -> String {
    format!(
        "The prompt invokes the agent command or skill `{command}`. Write only the argument text that follows it (do not repeat `{command}` itself, as it is prepended automatically), starting with a concise first line that reads naturally right after `{command}`. Follow any conventions shown for it in the project context."
    )
}

fn swarm_command_guidance(command: Option<&str>) -> Option<&'static str> {
    let lower = command?.trim().to_ascii_lowercase();
    match lower.as_str() {
        "/swarm" => Some(
            "This prompt targets `/swarm` multi-agent coordination. Preserve the swarm workflow, named worker ownership (no concurrent edits on the same file), shared board or workspace isolation, and `@verifier` step. Never execute the described task or simulate agents—return only the ready-to-use prompt.",
        ),
        "/boost" => Some(
            "This prompt targets `/boost` iterative deep-reasoning pipeline. Preserve the boost workflow: initial investigation/implementation, challenge/refinement rounds trying to break the prior attempt, and independent verification by the orchestrator. Never execute the described task or simulate agents—return only the ready-to-use prompt.",
        ),
        "/teamwork" => Some(
            "This prompt targets `/teamwork` multi-milestone coordination. Preserve the teamwork path, roles and adversarial gates (Sentinel, Project Orchestrator, Explorers, Workers, Critic, Challenger, Auditor, Success Auditor), and what-not-how scope. Never execute the described task or simulate agents—return only the ready-to-use prompt.",
        ),
        _ => None,
    }
}

const SKILLS_CATALOG_GUIDANCE: &str = "The project context lists installed skills and slash commands available to the agent. Treat them as capabilities the agent already has: do not spell out procedures a listed skill already covers, and name a command or skill only when the request directly asks for that workflow.";

const SKILLS_WITH_SWARM_GUIDANCE: &str = "Skills and swarm are both active. Write one single prompt that integrates them: the skills define the method and quality criteria of the work, and the swarm defines who does each part and how the work is coordinated. Assign the skill strategy to the subagents or steps where it applies, merge repeated steps and checks, and do not write one block per directive. If the two conflict, keep the user's intent and record the conflict in the open points section.";

fn language_rule(language: &str, request_for_lang: &str) -> String {
    let resolved = if language == "auto" {
        detect_language(request_for_lang)
    } else {
        Some(language)
    };
    if let Some(name) = resolved.and_then(language_name) {
        let headings = if name == "English" {
            String::new()
        } else {
            format!(
                " The section names in the shape only say what each part holds: write the headings in {name} too."
            )
        };
        return format!(
            "Write the final prompt in {name}.{headings} Keep code, identifiers, paths and error messages verbatim."
        );
    }
    if plainly_not_english(request_for_lang) {
        "Write the final prompt in the language the text inside <request> is written in, even when the project context is in another language. The section names in the shape are given in English only to say what each part holds: translate each of them into the language of the request, so that a prompt in another language than English has no English heading left. Keep code, identifiers, paths and error messages verbatim.".to_string()
    } else {
        "Write the final prompt in the language the text inside <request> is written in, even when the project context is in another language. The section names in the shape only say what each part holds: write the headings in that language too. Keep code, identifiers, paths and error messages verbatim.".to_string()
    }
}

/// `buildSystemPrompt`: junta as partes não vazias com uma linha em branco, na ordem do fork.
pub fn build_system_prompt(input: &SystemPromptInput<'_>) -> String {
    let is_system_target = input.target.is_system();
    let mut parts: Vec<String> = vec![if is_system_target {
        SYSTEM_BASE.trim_end().to_string()
    } else {
        BASE.to_string()
    }];
    match input
        .structure
        .filter(|s| s.sections.iter().any(|x| !x.trim().is_empty()))
    {
        Some(s) => parts.push(structure_shape(&s.sections)),
        None => parts.push(
            if is_system_target {
                input.style.system_rule()
            } else {
                input.style.rule()
            }
            .to_string(),
        ),
    }
    if (!is_system_target || input.active_command.is_some())
        && let Some(hint) = input.agent.and_then(agent_hint)
    {
        parts.push(hint.to_string());
    }
    if let Some(cmd) = input.active_command {
        parts.push(command_guidance(cmd));
    } else if !is_system_target && input.has_skills_catalog {
        parts.push(SKILLS_CATALOG_GUIDANCE.to_string());
    }
    if let Some(hint) = swarm_command_guidance(input.active_command) {
        parts.push(hint.to_string());
    }
    if (!is_system_target || input.active_command.is_some())
        && let Some(hint) =
            sdd_phase_hint(input.active_command, input.structure.map(|s| s.id.as_str()))
    {
        parts.push(hint.to_string());
    }
    let active = |directive: Option<&str>| {
        directive
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    let skill = active(input.skill_directive);
    let swarm = active(input.swarm_directive);
    let both = skill.is_some() && swarm.is_some();
    let has_swarm = swarm.is_some();
    parts.extend(skill);
    parts.extend(swarm);
    if both {
        parts.push(SKILLS_WITH_SWARM_GUIDANCE.to_string());
    }
    if let Some(command) = input.active_command.filter(|_| has_swarm) {
        parts.push(format!(
            "The request already starts with `{command}`, which is put back automatically and stays the only leading command: add no other command and describe the swarm coordination in the text."
        ));
    }
    parts.push(language_rule(input.language, input.request_for_lang));
    if !input.custom.trim().is_empty() {
        parts.push(format!(
            "Custom instructions from the user (follow them):\n{}",
            input.custom.trim()
        ));
    }
    if !input.rules.is_empty() {
        let list: Vec<String> = input.rules.iter().map(|r| format!("- {r}")).collect();
        parts.push(format!(
            "Rules from the user (always follow them; they win over the shape above):\n{}",
            list.join("\n")
        ));
    }
    parts.join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::find_structure;

    #[test]
    fn base_is_the_verbatim_spec_text() {
        assert!(BASE.starts_with("You are a prompt engineer for AI coding agents (Claude Code, Codex, Gemini CLI, OpenCode and similar)."));
        assert!(
            BASE.contains("Larger tasks. When the task has several steps or touches several files")
        );
        assert!(BASE.contains("Complete every part of this task before you end your turn. When a command fails or times out, find the cause and retry or try another way rather than stopping."));
        assert!(BASE.ends_with("the evidence rule above is enough for it."));
        assert_eq!(BASE.lines().filter(|l| l.starts_with("- ")).count(), 22);
        assert!(!BASE.contains('\r'));
    }

    #[test]
    fn style_rules_cover_all_styles() {
        assert_eq!(Style::ALL.len(), 9);
        for s in Style::ALL {
            assert!(!s.rule().is_empty());
            assert_eq!(Style::parse(s.as_str()), Some(s));
        }
        assert!(Style::Concise.rule().contains("at most four lines"));
        assert_eq!(Style::Detailed.label(), "Detailed spec");
        assert_eq!(Style::Plan.label(), "Plan first");
        assert_eq!(Style::BUILT_IN.len(), 8);
        assert!(!Style::BUILT_IN.contains(&Style::Custom));
        assert_eq!(Style::parse("custom:preset-1"), None);
    }

    #[test]
    fn agent_hints_match_in_order() {
        assert!(
            agent_hint("claude")
                .unwrap()
                .starts_with("Target is Claude Code")
        );
        assert!(
            agent_hint("Claude Code")
                .unwrap()
                .starts_with("Target is Claude Code")
        );
        assert!(
            agent_hint("codex")
                .unwrap()
                .starts_with("Target is OpenAI Codex CLI")
        );
        assert!(
            agent_hint("gemini-cli")
                .unwrap()
                .starts_with("Target is Gemini CLI")
        );
        assert!(agent_hint("aider").unwrap().starts_with("Target is Aider"));
        assert!(
            agent_hint("opencode")
                .unwrap()
                .starts_with("Target is a terminal coding agent")
        );
        assert!(
            agent_hint("goose")
                .unwrap()
                .starts_with("Target is a terminal coding agent")
        );
        assert_eq!(agent_hint("vim"), None);
    }

    #[test]
    fn sdd_hints() {
        assert_eq!(
            sdd_phase_hint(Some("/speckit.specify"), None),
            Some(SPEC_HINT)
        );
        assert_eq!(
            sdd_phase_hint(Some("/speckit-specify"), None),
            Some(SPEC_HINT)
        );
        assert_eq!(
            sdd_phase_hint(Some("/openspec:proposal"), None),
            Some(SPEC_HINT)
        );
        assert_eq!(sdd_phase_hint(None, Some("spec")), Some(SPEC_HINT));
        assert_eq!(
            sdd_phase_hint(Some("/speckit.clarify"), None),
            Some(CLARIFY_HINT)
        );
        assert_eq!(sdd_phase_hint(Some("/plan"), None), Some(PLAN_HINT));
        assert_eq!(sdd_phase_hint(None, Some("plan")), Some(PLAN_HINT));
        assert_eq!(
            sdd_phase_hint(Some("/speckit.implement"), None),
            Some(IMPLEMENT_HINT)
        );
        assert_eq!(
            sdd_phase_hint(Some("/speckit.tasks"), None),
            Some(TASKS_HINT)
        );
        assert_eq!(
            sdd_phase_hint(Some("/speckit.analyze"), None),
            Some(ANALYZE_HINT)
        );
        assert_eq!(
            sdd_phase_hint(Some("/speckit.checklist"), None),
            Some(CHECKLIST_HINT)
        );
        assert_eq!(
            sdd_phase_hint(Some("/speckit.converge"), None),
            Some(CONVERGE_HINT)
        );
        assert_eq!(
            sdd_phase_hint(Some("$openspec.apply"), None),
            Some(TASKS_HINT)
        );
        assert_eq!(
            sdd_phase_hint(Some("/constitution"), None),
            Some(CONSTITUTION_HINT)
        );
        assert_eq!(sdd_phase_hint(Some("/tdd"), None), None);
        assert_eq!(sdd_phase_hint(None, None), None);
    }

    #[test]
    fn swarm_command_guidance_is_prompt_only() {
        for (cmd, expected) in [
            ("/swarm", "`/swarm`"),
            ("/boost", "`/boost`"),
            ("/teamwork", "`/teamwork`"),
            ("/SWARM", "`/swarm`"),
        ] {
            let prompt = build_system_prompt(&SystemPromptInput {
                active_command: Some(cmd),
                request_for_lang: "refactor modules",
                ..Default::default()
            });
            assert!(prompt.contains(expected), "{cmd}: {prompt}");
            assert!(
                prompt.contains("Never execute the described task or simulate agents"),
                "{cmd}: {prompt}"
            );
        }
        assert_eq!(swarm_command_guidance(Some("/tdd")), None);
        assert_eq!(swarm_command_guidance(None), None);
    }

    #[test]
    fn cps10_comandos_fixture_and_invariants() {
        let raw = include_str!("../../../../docs/qa/spec-kit/fixtures/comandos.json");
        let root: serde_json::Value = serde_json::from_str(raw).expect("comandos.json válido");

        let parse_intent = |s: &str| match s {
            "specify" => SddIntent::Specify,
            "clarify" => SddIntent::Clarify,
            "plan" => SddIntent::Plan,
            "tasks" => SddIntent::Tasks,
            "implement" => SddIntent::Implement,
            "analyze" => SddIntent::Analyze,
            "checklist" => SddIntent::Checklist,
            "converge" => SddIntent::Converge,
            "openspec_proposal" => SddIntent::OpenSpecProposal,
            "openspec_apply" => SddIntent::OpenSpecApply,
            "constitution" => SddIntent::Constitution,
            other => panic!("intenção desconhecida na fixture: {other}"),
        };
        let parse_cap = |s: &str| match s {
            "read_only" => SddCapability::ReadOnly,
            "write" => SddCapability::Write,
            other => panic!("capacidade desconhecida na fixture: {other}"),
        };
        let parse_artifact = |s: &str| match s {
            "spec" => SddArtifact::Spec,
            "plan" => SddArtifact::Plan,
            "tasks" => SddArtifact::Tasks,
            other => panic!("artefato desconhecido na fixture: {other}"),
        };

        let mut cps10_hints = std::collections::HashSet::new();
        for case in root["cps10_comandos"].as_array().unwrap() {
            let texto = case["texto"].as_str().unwrap();
            let info = recognize_sdd_command(texto).expect("comando CPS10 reconhecido");
            assert_eq!(info.literal, case["comando_literal"].as_str().unwrap());
            assert_eq!(
                info.intent,
                parse_intent(case["intencao"].as_str().unwrap())
            );
            assert_eq!(
                info.capability,
                parse_cap(case["capacidade"].as_str().unwrap())
            );
            assert_eq!(info.rest, case["resto"].as_str().unwrap());

            let expected_missing: Vec<SddArtifact> = case["insumos_ausentes_vazio"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| parse_artifact(v.as_str().unwrap()))
                .collect();
            assert_eq!(sdd_missing_inputs(info.intent, &[], None), expected_missing);

            // Comando literal intacto após restore_lead_command e cada prefixo tem hint próprio
            let hint = sdd_intent_hint(info.intent);
            assert!(
                cps10_hints.insert(hint),
                "hint duplicado para {:?}",
                info.intent
            );
            assert_eq!(restore_lead_command(&info.literal, &info.rest), texto);
        }
        assert_eq!(cps10_hints.len(), 6);

        for case in root["variantes"].as_array().unwrap() {
            let texto = case["texto"].as_str().unwrap();
            let info = recognize_sdd_command(texto).expect("variante reconhecida");
            assert_eq!(info.literal, case["comando_literal"].as_str().unwrap());
            assert_eq!(
                info.intent,
                parse_intent(case["intencao"].as_str().unwrap())
            );
            assert_eq!(
                info.capability,
                parse_cap(case["capacidade"].as_str().unwrap())
            );
            assert_eq!(info.rest, case["resto"].as_str().unwrap());
        }

        for texto in root["fluxo_comum"].as_array().unwrap() {
            let s = texto.as_str().unwrap();
            assert_eq!(
                recognize_sdd_command(s),
                None,
                "não deve reconhecer fluxo comum: {s}"
            );
        }

        for case in root["contextos_insumos"].as_array().unwrap() {
            let intent = parse_intent(case["intencao"].as_str().unwrap());
            let labels: Vec<&str> = case["contexto"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap())
                .collect();
            let expected: Vec<SddArtifact> = case["ausentes"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| parse_artifact(v.as_str().unwrap()))
                .collect();
            assert_eq!(sdd_missing_inputs(intent, &labels, None), expected);
        }
    }

    #[test]
    fn system_prompt_order_and_parts() {
        let rules = vec!["use pnpm".to_string(), "no emojis".to_string()];
        let input = SystemPromptInput {
            style: Style::Bugfix,
            agent: Some("codex"),
            active_command: Some("/tdd"),
            request_for_lang: "fix the login",
            custom: "Be brief.",
            rules: &rules,
            ..Default::default()
        };
        let s = build_system_prompt(&input);
        let pos = |needle: &str| s.find(needle).unwrap_or_else(|| panic!("missing {needle}"));
        assert!(s.starts_with(BASE));
        assert!(pos("Shape: a bug-fix brief") < pos("Target is OpenAI Codex CLI"));
        assert!(
            pos("Target is OpenAI Codex CLI")
                < pos("The prompt invokes the agent command or skill `/tdd`")
        );
        assert!(pos("The prompt invokes") < pos("Write the final prompt in"));
        assert!(
            pos("Write the final prompt in")
                < pos("Custom instructions from the user (follow them):\nBe brief.")
        );
        assert!(
            pos("Custom instructions")
                < pos(
                    "Rules from the user (always follow them; they win over the shape above):\n- use pnpm\n- no emojis"
                )
        );
        assert!(!s.contains("lists installed skills"));
    }

    #[test]
    fn skills_catalog_only_without_active_command() {
        let with = SystemPromptInput {
            has_skills_catalog: true,
            ..Default::default()
        };
        assert!(build_system_prompt(&with).contains("The project context lists installed skills"));
        let both = SystemPromptInput {
            has_skills_catalog: true,
            active_command: Some("/tdd"),
            ..Default::default()
        };
        assert!(!build_system_prompt(&both).contains("The project context lists installed skills"));
    }

    #[test]
    fn structure_replaces_style_shape() {
        let spec = find_structure("spec", &[]).unwrap();
        let input = SystemPromptInput {
            structure: Some(&spec),
            ..Default::default()
        };
        let s = build_system_prompt(&input);
        assert!(s.contains("Shape: write the prompt under exactly these headings, in this order:\n1. Goal & user value\n2. User scenarios"));
        assert!(s.contains("7. Open questions\nUse the headings as given"));
        assert!(!s.contains("Shape: a one-line goal"));
        assert!(s.contains("This prompt is for a specification phase"));
    }

    #[test]
    fn language_rule_variants() {
        let en = language_rule("en", "x");
        assert_eq!(
            en,
            "Write the final prompt in English. Keep code, identifiers, paths and error messages verbatim."
        );
        let pt = language_rule("pt", "x");
        assert!(pt.starts_with("Write the final prompt in Portuguese. The section names in the shape only say what each part holds: write the headings in Portuguese too."));
        let vi = language_rule("auto", "panel mở chậm quá, sửa đi");
        assert!(vi.starts_with("Write the final prompt in Vietnamese."));
        let unresolved = language_rule("auto", "add a dark mode toggle");
        assert!(unresolved.contains("write the headings in that language too"));
        // não detectado, mas claramente não-inglês: traduz cada cabeçalho
        let plain = language_rule("auto", "ok, dùng cách 2 đi hả");
        assert!(
            plain.starts_with("Write the final prompt in Vietnamese.")
                || plain.contains("translate each of them")
        );
        let unknown = language_rule("auto", "café résumé naïve façade");
        assert!(unknown.contains("translate each of them"), "{unknown}");
    }

    #[test]
    fn agent_hint_table_metadata_invariants() {
        let date_re = Regex::new(r"^\d{4}-\d{2}-\d{2}$").unwrap();
        let table = agent_hint_table();
        assert!(!table.is_empty());
        for entry in table {
            assert!(!entry.target.trim().is_empty(), "target vazio");
            assert!(!entry.pattern.trim().is_empty(), "pattern vazio");
            assert!(!entry.hint.trim().is_empty(), "hint vazio");
            assert!(!entry.source.trim().is_empty(), "source vazio");
            assert!(
                date_re.is_match(entry.verified_at),
                "verified_at inválido para {}: {}",
                entry.target,
                entry.verified_at
            );
            assert_eq!(
                entry.model_pattern, None,
                "nenhuma dica por modelo sem medição R1: {}",
                entry.target
            );
        }
    }

    #[test]
    fn agent_hint_fixture_parity() {
        let raw = include_str!("../../../../docs/qa/refinamento/dicas-destino.json");
        let cases: serde_json::Value =
            serde_json::from_str(raw).expect("dicas-destino.json válido");
        let list = cases.as_array().expect("lista de casos");
        assert!(!list.is_empty());
        for case in list {
            let agent = case["agent"].as_str().unwrap();
            let model = case["model"].as_str();
            let entry = agent_hint_for(agent, model);
            assert_eq!(
                entry.map(|e| e.target),
                case["target"].as_str(),
                "target divergente para agent={agent:?}, model={model:?}"
            );
            assert_eq!(
                entry.map(|e| e.hint),
                case["hint"].as_str(),
                "hint divergente para agent={agent:?}, model={model:?}"
            );
            assert_eq!(
                entry.map(|e| e.source),
                case["source"].as_str(),
                "source divergente para agent={agent:?}, model={model:?}"
            );
            assert_eq!(
                entry.map(|e| e.verified_at),
                case["verifiedAt"].as_str(),
                "verifiedAt divergente para agent={agent:?}, model={model:?}"
            );
            if model.is_none() {
                assert_eq!(agent_hint(agent), case["hint"].as_str());
            }
        }
    }
}
