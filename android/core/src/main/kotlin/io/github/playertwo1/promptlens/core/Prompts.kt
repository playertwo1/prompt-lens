package io.github.playertwo1.promptlens.core

import java.util.Locale
import java.util.regex.Pattern

/** Alvo ortogonal da otimização: prompt de usuário (padrão) ou system prompt reutilizável. */
enum class OptimizationTarget(val id: String) {
    USER_PROMPT("user_prompt"),
    SYSTEM_PROMPT("system_prompt"),
    ;

    companion object {
        val DEFAULT: OptimizationTarget = USER_PROMPT

        fun parse(id: String?): OptimizationTarget? = entries.firstOrNull { it.id == id?.trim() }

        fun fromWireName(raw: String?): OptimizationTarget = parse(raw) ?: DEFAULT
    }
}

/** Estilo de prompt (`Style` do Rust), com o id estável e a regra de forma (`STYLE_RULES`). */
enum class Style(val id: String, val label: String, val rule: String, val systemRule: String) {
    BALANCED(
        "balanced",
        "Balanced",
        "Shape: a one-line goal, then short sections only where useful: Context, Requirements, Constraints, Done when. Keep it compact; small requests stay small.",
        "Shape: a compact, reusable system prompt with short sections only where useful: Role, Principles, Workflow & constraints, Output format, Escalation & boundaries. Keep it clear and concise; small personas or rule sets stay compact.",
    ),
    CONCISE(
        "concise",
        "Concise",
        "Shape: a tight, unambiguous prompt of at most four lines, each a single sentence of at most about 25 words (about 500 characters in all). The first line is the task; the lines after it say only what the agent could not work out from the project itself. Fix grammar and vagueness; remove filler. No sections or headings; add one open question only if it blocks the task. The last line names the one command that checks the change and asks for its output, in one sentence. Brevity wins here: apply the other rules in as few words as possible, and leave out reasons, assumptions, anything the project's rule files already say, files and search hints the agent can find itself, things to leave alone that the request did not mention, and the \"Larger tasks\" additions.",
        "Shape: a tight, unambiguous reusable system prompt of at most four short lines or bullets (about 500 characters in all), with no headings. State the role, essential behavioral rules, output expectations, and hard refusal or escalation boundaries in as few words as possible; remove filler and leave out background or rationale.",
    ),
    DETAILED(
        "detailed",
        "Detailed spec",
        "Shape: a full spec with sections: Goal, Background, Requirements (numbered), Constraints / non-goals, Edge cases, Acceptance criteria, Deliverables. Be thorough but do not pad.",
        "Shape: a comprehensive reusable system prompt with sections: Role & scope, Core principles, Operating workflow, Constraints & non-goals, Output format, Edge cases & failure handling, Escalation & refusal boundaries. Be thorough and concrete without padding.",
    ),
    BUGFIX(
        "bugfix",
        "Bug fix",
        "Shape: a bug-fix brief: Symptom (actual vs expected), Reproduction steps (if known), Suspected area (only if given), Investigation steps (find the root cause before changing code), Fix requirements (minimal change, no unrelated refactors; other problems found on the way are reported, not fixed), Verification (add or update a regression test, run the relevant tests).",
        "Shape: a reusable debugging-specialist system prompt covering Role, Diagnostic workflow (reproduce and isolate root cause before proposing edits), Fix constraints (minimal scoped changes, preserve existing behavior), Verification expectations, and Escalation boundaries.",
    ),
    FEATURE(
        "feature",
        "New feature",
        "Shape: a feature brief: Goal and user value, Behaviour / requirements, UI or API surface (if relevant), Constraints (match existing patterns, no new dependencies unless needed), Tests to add, Done when.",
        "Shape: a reusable feature-engineering system prompt covering Role, Design & architecture principles, Implementation constraints (follow existing conventions, avoid unnecessary dependencies), Output & testing expectations, and Clarification boundaries.",
    ),
    REFACTOR(
        "refactor",
        "Refactor",
        "Shape: a refactor brief: Target code, Motivation, Desired structure, Scope (inside the target code the agent may merge repeated code and reshape it as it sees fit; code outside it stays as it is), Hard constraint that behaviour must not change, Steps in small safe increments, Verification (existing tests pass; add tests first if coverage is missing).",
        "Shape: a reusable refactoring-specialist system prompt covering Role, Behavior-preservation invariants, Incremental refactoring workflow, Scope boundaries, Verification expectations, and Escalation rules.",
    ),
    REVIEW(
        "review",
        "Code review",
        "Shape: a code-review request: What to review (diff, branch or files), Focus areas (correctness, edge cases, security, performance, readability, tests), Output format (findings grouped by severity with file:line and a suggested fix). Tell the agent not to modify code unless asked.",
        "Shape: a reusable code-review specialist system prompt covering Role, Review criteria (correctness, edge cases, security, performance, maintainability, tests), Output format (severity-grouped findings with file:line and concrete fixes), and Read-only / non-editing boundaries.",
    ),
    PLAN(
        "plan",
        "Plan first",
        "Shape: ask the agent to plan before coding: first explore the relevant code and write a short step-by-step plan with risks and open questions, then wait for confirmation (or proceed if the plan is low-risk, say which). Include the goal and requirements.",
        "Shape: a reusable planning-specialist system prompt covering Role, Exploration-first workflow, Plan structure (steps, interfaces, risks, open questions), Confirmation gates before execution, and Boundaries.",
    ),
    CUSTOM(
        "custom",
        "Custom only",
        "Follow the custom instructions below for the shape and content of the prompt.",
        "Follow the custom instructions below for the shape and content of the system prompt.",
    ),
    ;

    fun ruleFor(target: OptimizationTarget): String = when (target) {
        OptimizationTarget.USER_PROMPT -> rule
        OptimizationTarget.SYSTEM_PROMPT -> systemRule
    }

    companion object {
        fun parse(id: String): Style? = entries.firstOrNull { it.id == id }
    }
}

private fun asciiLower(cp: Int): Int = if (cp in 'A'.code..'Z'.code) cp + 32 else cp

/** Entrada estruturada de dica por destino (com fonte e data de verificação). */
data class AgentHintEntry(
    val target: String,
    val pattern: String,
    val modelPattern: String? = null,
    val hint: String,
    val source: String,
    val verifiedAt: String,
)

private val AGENT_HINT_TABLE: List<AgentHintEntry> = listOf(
    AgentHintEntry(
        target = "antigravity",
        pattern = "antigravity|${Rx.B}agy${Rx.B}",
        modelPattern = null,
        hint = "Target is Google Antigravity: state what you want, explicit constraints, and how to verify; leave planning, task splitting, and worker coordination to Antigravity.",
        source = "https://antigravity.google/docs/swarm/",
        verifiedAt = "2026-12-25",
    ),
    AgentHintEntry(
        target = "claude",
        pattern = "claude",
        modelPattern = null,
        hint = "Target is Claude Code: write sections as Markdown headings (do not mix in XML tags) and state the exact verification command. Leave how it plans and tracks the work to it.",
        source = "https://platform.claude.com/docs/en/build-with-claude/prompt-engineering/claude-prompting-best-practices",
        verifiedAt = "2026-12-25",
    ),
    AgentHintEntry(
        target = "codex",
        pattern = "codex",
        modelPattern = null,
        hint = "Target is OpenAI Codex CLI: prefer short imperative bullet points, explicit file paths and the exact test/lint command to run; avoid long prose.",
        source = "https://developers.openai.com/codex/subagents",
        verifiedAt = "2026-12-25",
    ),
    AgentHintEntry(
        target = "gemini",
        pattern = "gemini",
        modelPattern = null,
        hint = "Target is Gemini CLI: clear numbered steps, explicit file paths, and what to verify at the end.",
        source = "https://ai.google.dev/gemini-api/docs/prompting-strategies",
        verifiedAt = "2026-12-25",
    ),
    AgentHintEntry(
        target = "aider",
        pattern = "aider",
        modelPattern = null,
        hint = "Target is Aider: name the files to add to the chat first, then the change; keep it concise.",
        source = "https://aider.chat/docs/usage/tips.html",
        verifiedAt = "2026-12-25",
    ),
    AgentHintEntry(
        target = "terminal-agent",
        pattern = "opencode|amp|cursor|droid|pi${Rx.B}|qwen|kimi|goose|cline",
        modelPattern = null,
        hint = "Target is a terminal coding agent: explicit file paths, clear steps, exact verification command.",
        source = "internal:promptlens-default",
        verifiedAt = "2026-12-25",
    ),
)

private val AGENT_HINT_REGEXES: List<Pair<Pattern, Pattern?>> = AGENT_HINT_TABLE.map { entry ->
    Pair(
        Rx.compile(entry.pattern, true),
        entry.modelPattern?.let { Rx.compile(it, true) },
    )
}

/** Tabela ordenada de dicas por destino. */
fun agentHintTable(): List<AgentHintEntry> = AGENT_HINT_TABLE

/** Busca a entrada de dica mais específica para o agente e modelo informados. */
fun agentHintFor(agent: String, model: String? = null): AgentHintEntry? {
    if (!model.isNullOrBlank()) {
        for (i in AGENT_HINT_TABLE.indices) {
            val (re, modelRe) = AGENT_HINT_REGEXES[i]
            if (re.matcher(agent).find() && modelRe != null && modelRe.matcher(model).find()) {
                return AGENT_HINT_TABLE[i]
            }
        }
    }
    for (i in AGENT_HINT_TABLE.indices) {
        val entry = AGENT_HINT_TABLE[i]
        val (re, _) = AGENT_HINT_REGEXES[i]
        if (entry.modelPattern == null && re.matcher(agent).find()) {
            return entry
        }
    }
    return null
}

/** Dica específica do agente alvo (primeira regra que casa), ou null. */
internal fun agentHint(agent: String): String? = agentHintFor(agent, null)?.hint

private val SDD_PATTERNS: List<Pattern> = listOf(
    "^(?:speckit\\.)?specify\\z",
    "^openspec\\.(?:proposal|new)\\z",
    "^(?:speckit\\.)?clarify\\z",
    "^(?:speckit\\.)?plan\\z",
    "^(?:speckit\\.)?tasks\\z",
    "^(?:speckit\\.)?implement\\z",
    "^(?:speckit\\.)?analyze\\z",
    "^(?:speckit\\.)?checklist\\z",
    "^(?:speckit\\.)?converge\\z",
    "^openspec\\.apply\\z",
    "^(?:speckit\\.)?constitution\\z",
).map { Rx.compile(it) }

private const val SPEC_HINT =
    "This prompt is for a specification phase (what and why): focus on user goals, user scenarios, functional behaviour, edge cases and measurable success criteria. Leave out internal implementation details—source file paths, symbol names, file edits, code structure and frameworks—even if they appear in the project context, unless the user explicitly named or constrained them."
private const val CLARIFY_HINT =
    "This prompt is for a clarification phase: focus on surfacing ambiguities, missing decisions and edge cases in the active specification before planning or coding."
private const val PLAN_HINT =
    "This prompt is for a technical planning phase: ground the design in the project constitution, active specification, stack and architecture; cover affected areas, data or interface contracts, risks and verification."
private const val TASKS_HINT =
    "This prompt drives task breakdown or implementation from an existing specification and plan: anchor it to the active spec, plan or tasks files in the project context, keep scope tied to the requested work, and state the exact verification command."
private const val IMPLEMENT_HINT =
    "This prompt drives implementation from an existing specification, plan and task list: anchor changes to the active spec, plan and tasks in the project context, keep edits minimal and scoped to the requested work, and state the exact verification command."
private const val ANALYZE_HINT =
    "This prompt is for cross-artifact read-only analysis: compare the active specification, plan and tasks for consistency, gaps, ambiguities and contradictions without modifying any files."
private const val CHECKLIST_HINT =
    "This prompt is for requirements quality review: audit whether the active specification and plan have clear, complete, testable and unambiguous requirements, and list gaps or checklist items without inventing scope."
private const val CONVERGE_HINT =
    "This prompt is for delivery-to-intent convergence: compare the delivered implementation and evidence against the active specification, plan and tasks, and only propose targeted fixes for gaps or divergences without applying edits automatically."
private const val CONSTITUTION_HINT =
    "This prompt defines or updates project-wide engineering principles: write concrete, verifiable constraints tailored to the project stack and conventions rather than vague slogans."

/** `sddPhaseHint(command, structureId)`. */
fun sddPhaseHint(command: String?, structureId: String?): String? {
    val trimmed = (command ?: "").trim()
    val hasPrefix = trimmed.startsWith('/') || trimmed.startsWith('$') || trimmed.startsWith('@')
    if (hasPrefix) {
        val sb = StringBuilder()
        trimmed.substring(1).codePoints().forEach { cp ->
            sb.appendCodePoint(
                when (cp) {
                    '-'.code, '_'.code, ':'.code -> '.'.code
                    else -> asciiLower(cp)
                },
            )
        }
        val cmd = sb.toString()
        fun m(i: Int): Boolean = SDD_PATTERNS[i].matcher(cmd).find()
        when {
            m(0) || m(1) -> return SPEC_HINT
            m(2) -> return CLARIFY_HINT
            m(3) -> return PLAN_HINT
            m(4) || m(9) -> return TASKS_HINT
            m(5) -> return IMPLEMENT_HINT
            m(6) -> return ANALYZE_HINT
            m(7) -> return CHECKLIST_HINT
            m(8) -> return CONVERGE_HINT
            m(10) -> return CONSTITUTION_HINT
        }
    }
    return when (structureId) {
        "spec" -> SPEC_HINT
        "plan" -> PLAN_HINT
        else -> null
    }
}

/** `structureShape(sections)`: forma com títulos fixos, na ordem dada. */
fun structureShape(sections: List<String>): String {
    val list = sections.mapIndexed { i, s -> "${i + 1}. $s" }.joinToString("\n")
    return "Shape: write the prompt under exactly these headings, in this order:\n" +
        list +
        "\nUse the headings as given, translated into the output language when they are in another language. Add no other headings: put open questions or assumptions under the closest heading. Leave a heading out only when nothing in the request or the context belongs under it; never invent content to fill one."
}

private const val SKILLS_CATALOG_GUIDANCE =
    "The project context lists installed skills and slash commands available to the agent. Treat them as capabilities the agent already has: do not spell out procedures a listed skill already covers, and name a command or skill only when the request directly asks for that workflow."

private fun commandGuidance(command: String): String = "The prompt invokes the agent command or skill `$command`. Write only the argument text that follows it (do not repeat `$command` itself, as it is prepended automatically), starting with a concise first line that reads naturally right after `$command`. Follow any conventions shown for it in the project context."

/**
 * Diretriz C2.3 de preservação de argumentos declarados, aspas, ordem e valores literais.
 * Mantida separada de [commandGuidance] para preservar paridade byte a byte com a fixture
 * compartilhada `prompts.json` até que `crates/promptlens-core/src/prompts/mod.rs` seja atualizado
 * em conjunto na integração.
 */
fun argumentPreservationGuidance(command: String): String =
    "Preserve declared arguments, quotes (for example, file names with spaces), order, and literal values for `$command` during generation, refinement, and continuation. Treat any argument-hint as visual help only, and never execute the command."

/** Diretriz extra para comandos embutidos de coordenação (`/swarm`, `/boost`, `/teamwork`). */
internal fun swarmCommandGuidance(activeCommand: String?): String? {
    val normalized = activeCommand?.trim()?.lowercase(Locale.ROOT) ?: return null
    return when (normalized) {
        "/swarm" ->
            "This prompt targets `/swarm` multi-agent coordination. Preserve the swarm workflow, named worker ownership (no concurrent edits on the same file), shared board or workspace isolation, and `@verifier` step. Never execute the described task or simulate agents—return only the ready-to-use prompt."
        "/boost" ->
            "This prompt targets `/boost` iterative deep-reasoning pipeline. Preserve the boost workflow: initial investigation/implementation, challenge/refinement rounds trying to break the prior attempt, and independent verification by the orchestrator. Never execute the described task or simulate agents—return only the ready-to-use prompt."
        "/teamwork" ->
            "This prompt targets `/teamwork` multi-milestone coordination. Preserve the teamwork path, roles and adversarial gates (Sentinel, Project Orchestrator, Explorers, Workers, Critic, Challenger, Auditor, Success Auditor), and what-not-how scope. Never execute the described task or simulate agents—return only the ready-to-use prompt."
        else -> null
    }
}

private fun languageRule(language: String, requestForLang: String): String {
    val resolved = if (language == "auto") detectLanguage(requestForLang) else language
    val name = resolved?.let { languageName(it) }
    if (name != null) {
        val headings = if (name == "English") {
            ""
        } else {
            " The section names in the shape only say what each part holds: write the headings in $name too."
        }
        return "Write the final prompt in $name.$headings Keep code, identifiers, paths and error messages verbatim."
    }
    return if (plainlyNotEnglish(requestForLang)) {
        "Write the final prompt in the language the text inside <request> is written in, even when the project context is in another language. The section names in the shape are given in English only to say what each part holds: translate each of them into the language of the request, so that a prompt in another language than English has no English heading left. Keep code, identifiers, paths and error messages verbatim."
    } else {
        "Write the final prompt in the language the text inside <request> is written in, even when the project context is in another language. The section names in the shape only say what each part holds: write the headings in that language too. Keep code, identifiers, paths and error messages verbatim."
    }
}

/** Entrada de [buildSystemPrompt]. */
data class SystemPromptInput(
    val target: OptimizationTarget = OptimizationTarget.USER_PROMPT,
    val style: Style = Style.BALANCED,
    val structure: Structure? = null,
    val agent: String? = null,
    val activeCommand: String? = null,
    val hasSkillsCatalog: Boolean = false,
    /** `auto` ou um código de [languageName]. */
    val language: String = "auto",
    /** Pedido já sem o comando inicial (base da detecção de idioma). */
    val requestForLang: String = "",
    val custom: String = "",
    val rules: List<String> = emptyList(),
)

/** `buildSystemPrompt`: junta as partes não vazias com uma linha em branco, na ordem do fork. */
fun buildSystemPrompt(input: SystemPromptInput): String {
    val base = when (input.target) {
        OptimizationTarget.USER_PROMPT -> BASE_PROMPT
        OptimizationTarget.SYSTEM_PROMPT -> SYSTEM_BASE_PROMPT
    }
    val parts = mutableListOf(base)
    val shaped = input.structure?.takeIf { s -> s.sections.any { it.rustTrim().isNotEmpty() } }
    parts += if (shaped != null) structureShape(shaped.sections) else input.style.ruleFor(input.target)
    val includeCodingTaskHints = input.target == OptimizationTarget.USER_PROMPT || input.activeCommand != null
    if (includeCodingTaskHints) {
        input.agent?.let { agentHint(it) }?.let { parts += it }
    }
    if (input.activeCommand != null) {
        parts += commandGuidance(input.activeCommand)
    } else if (input.target == OptimizationTarget.USER_PROMPT && input.hasSkillsCatalog) {
        parts += SKILLS_CATALOG_GUIDANCE
    }
    swarmCommandGuidance(input.activeCommand)?.let { parts += it }
    val sddStructureId = if (input.target == OptimizationTarget.USER_PROMPT) input.structure?.id else null
    if (includeCodingTaskHints) {
        sddPhaseHint(input.activeCommand, sddStructureId)?.let { parts += it }
    }
    parts += languageRule(input.language, input.requestForLang)
    if (input.custom.rustTrim().isNotEmpty()) {
        parts += "Custom instructions from the user (follow them):\n" + input.custom.rustTrim()
    }
    if (input.rules.isNotEmpty()) {
        parts += "Rules from the user (always follow them; they win over the shape above):\n" +
            input.rules.joinToString("\n") { "- $it" }
    }
    return parts.joinToString("\n\n")
}
