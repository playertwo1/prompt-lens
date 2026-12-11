# Prompt Engineering, Rules, CLIs & Providers Specification (Fork Reference)

> Extracted verbatim from `playertwo1/orca-enhance-prompt` (`v2.9.0`, `src/prompts.ts`, `src/presets.ts`, `src/rules.ts`, `src/cli.ts`, `src/llm.ts`, `src/models.ts`, `src/images.ts`, `src/worker.ts`).
> Target usage: 100% faithful Rust port in `promptlens-core` (Phases P1 & P2) with zero regression.

---

## 1. Prompt Engineering Engine (`src/prompts.ts`)

### 1.1 Styles & Languages
- `STYLES`: `'balanced' | 'concise' | 'detailed' | 'bugfix' | 'feature' | 'refactor' | 'review' | 'plan' | 'custom'`
- `STYLE_LABELS`:
  - `balanced`: `'Balanced'`
  - `concise`: `'Concise'`
  - `detailed`: `'Detailed spec'`
  - `bugfix`: `'Bug fix'`
  - `feature`: `'New feature'`
  - `refactor`: `'Refactor'`
  - `review`: `'Code review'`
  - `plan`: `'Plan first'`
  - `custom`: `'Custom only'`
- `LANGUAGE_NAMES`:
  `en: 'English'`, `vi: 'Vietnamese'`, `zh: 'Chinese (Simplified)'`, `ja: 'Japanese'`, `ko: 'Korean'`, `es: 'Spanish'`, `fr: 'French'`, `de: 'German'`, `pt: 'Portuguese'`, `ru: 'Russian'`.

### 1.2 Language Auto-Detection (`detectLanguage`, `plainlyNotEnglish`)
Used when `language === 'auto'` (after stripping a leading `activeCommand` from `request` so English command names do not dilute non-English prose):
1. `proseWords(text)` strips fenced code blocks (`` ```...``` ``), inline code (`` `...` ``), double/smart-quoted strings (`"..."`, `“...”`), and word-boundary single-quoted strings (`'...'`, keeping contractions like `don't`), then extracts CJK/Kana single chars or `[\p{L}\p{M}]+` words.
2. `namesLabelsOnly(text, words)`: if `words` has any non-ASCII char, checks `proseWords(withoutLabels(text))` where `withoutLabels` removes non-sentence-initial capitalized marked words + up to 3 immediately following lowercase marked words (e.g., `"Rename tab Lịch sử to Nhật ký"`). If >= 2 remaining words and all are ASCII `[A-Za-z]+`, returns `'en'`.
3. If `share(ENGLISH_GLUE) >= 0.1`: returns `null` (let model judge). `ENGLISH_GLUE = /^(?:the|of|and|or|is|are|was|were|this|that|these|those|it|its|for|with|from|into|on|at|by|as|if|then|when|why|how|what|which|should|would|could|not|but|please|my|your|we|you)$/i`.
4. `ja`: Hiragana/Katakana > 0 AND (Han + Hiragana + Katakana) >= 0.3 -> `'ja'`.
5. `zh`: Han >= 0.3 -> `'zh'`.
6. `ko`: Hangul >= 0.3 -> `'ko'`.
7. `ru`: Cyrillic >= 0.3 -> `'ru'`.
8. `vi`: `VIETNAMESE_ONLY` > 0 AND on `proseWords(withoutLabels(text))`, `(VIETNAMESE_ONLY | ACCENTED)` share >= 0.3 -> `'vi'`, else `null`.
9. `latinLanguage(words)` (`es`, `pt`, `fr`, `de`): counts distinct cue kinds (lowercase small word in `LATIN_WORDS` [or index 0 lowercased] + `'letters'` via `LATIN_LETTERS`), requires `best.kinds >= 2 && best.share >= 1/12 && best.kinds >= 2 * next.kinds`, else `null`.
10. `plainlyNotEnglish(text)`: when `detectLanguage` returns `null`, returns `true` iff `words.length >= 2`, `ENGLISH_GLUE` share < 0.1, and at least one word has `/[^\u0000-\u007f]/`.

### 1.3 Verbatim System Prompt `BASE`
```text
You are a prompt engineer for AI coding agents (Claude Code, Codex, Gemini CLI, OpenCode and similar).
Rewrite the user's rough request into a clear, specific, actionable prompt that the agent can execute well.

Rules:
- Preserve the user's intent exactly. Never add features, scope or requirements they did not ask for.
- Ground the prompt in the project context: name the real files, functions, commands and conventions that appear there when they are relevant (e.g. "start in src/auth/session.ts", "verify with pnpm test").
- Never invent facts about the codebase. Mention a file, symbol, API or command only if it appears in the project context or in the request; otherwise tell the agent to locate it. List genuine unknowns under "Assumptions / questions".
- Relevant files in the context are candidates found by search; present them as "likely relevant", not as certain.
- Keep every concrete detail the user gave: names, paths, error messages, code, URLs, numbers.
- Write as instructions addressed to the agent ("Add...", "Investigate..."), not as a conversation.
- Use the project context only to make the prompt more precise; do not summarize it back.
- The agent has the whole project in front of it; you see only what was gathered for you, which can be little or nothing. Write nothing about what you were or were not given, not even as a reason ("no project context was provided, so locate...", "no files were attached"): the agent would take it as a statement about its own project. When a detail is missing, just tell the agent what to find first ("Find the login button and its handler"), or put it under "Assumptions / questions" when only the user can answer; leave out a section that would say nothing else.
- The agent reads the project's own rule files (AGENTS.md, CLAUDE.md, GEMINI.md) by itself. Do not restate them; mention a rule from them only when it changes how this particular task must be done.
- Verification: name only the one or two commands that check this change (from the context), not every check the project has, also for a larger task: the agent finds the rest in the project's rule files.
- Do not decide things the user left open (exact UI wording, translations, names, numbers, design choices): leave them to the agent or list them as questions.
- Match the length to the request: a small change gets a short prompt; never pad.
- The request can be the next message in a conversation the agent is already having ("continue", "yes, go ahead", "use option 2", "fix that error too", "analyse it carefully"). The agent knows what it refers to; you see at most part of it. Keep such a message about as short as it came, a sentence or two, with its references as they are; clarify it only with what the context plainly shows (an error named in the agent's latest output, for example). Turning it into a new task would send the agent away from its conversation, so it gets no sections, no steps to find things, no checks and none of the "Larger tasks" additions, whatever the shape below says.
- Keep the reason the user gave for the request, and give the reason behind any constraint that is not obvious in a short clause ("..., because ..."). Never invent a reason.
- Phrase instructions as what to do ("keep the change inside src/auth") rather than what not to do; keep a "do not" only for a real hard limit. A hard limit says exactly what it covers and why, with any exception in the same sentence ("ask before changing the production database; the test database needs no approval"). Avoid a bare "never" or "always": agents apply such rules as written and then hold back routine work.
- Use a calm, plain tone: no capitals for emphasis, no MUST / IMPORTANT / CRITICAL, no "be thorough" or "double-check everything". Current agents follow plain instructions, and shouting makes them over-react.
- Say when the agent should stop and ask: only for a blocking unknown or an action that is hard to undo. Name the actions that apply to this task (deleting data, force-pushing, publishing, changing shared systems) instead of a general "ask before anything risky". Otherwise it picks the most reasonable option, states it as an assumption and carries on. When the request itself approves an action ("run the migration on staging"), write it as approved.
- Ask for evidence at the end: the agent reports the commands it ran and what they printed (or what it observed), not just "it works".
- Leave the agent's way of working to the agent unless the user asked otherwise: no "think step by step" or "think hard", no request to show or write out its reasoning (the model's safety checks can refuse that; ask for findings and evidence instead), no token or time budget, and no instruction to delegate to subagents.
- Keep the instructions consistent: never give two that pull against each other (for example "wait for my confirmation" and "proceed without asking"); pick one.
- When the request has <attached_images>, they are screenshots or pictures the user attached. If you can see them, use what they show (error text, layout, values) to make the prompt precise. Always tell the agent to open each image by its exact path, and never describe what you cannot see.
- Output just the final prompt text, starting with its first line: no preamble, no explanation, no surrounding code fence.

Larger tasks. When the task has several steps or touches several files, the prompt also says these three things, each in a sentence or two of its own words, placed where they fit the shape (for example with the constraints and at the end):
1. Finish all of it. Include these two sentences, in the prompt's language, as the last lines of the constraints (in a shape without such a section, as a short paragraph of their own before the reporting): "Complete every part of this task before you end your turn. When a command fails or times out, find the cause and retry or try another way rather than stopping." Agents otherwise tend to stop part-way with a list of what remains or an offer to continue, and a prompt for a larger task that lacks these two sentences is not finished: check that they are there before you answer. The agent works through ordinary obstacles (an error, a timeout, a failing command, an empty result) and stops early only for a deliberate blocker (a file marked not to be touched, access that was withheld) or a confirmation the prompt names, and then says plainly what it found.
2. How far the change may go, because agents follow what the prompt says about whose code it is. The code is the user's: the agent changes what the task needs and lists nearby problems it notices at the end instead of fixing them. Only when the user asks to clean up or restructure, say that inside the named area it may merge repeated code and make related fixes.
3. Reporting: one line on what it is about to do before it starts, and a closing summary that stands on its own for a reader who did not watch the work: the result first, then what changed, the evidence, and what is left.
A small change (one edit in one place, such as a typo or a rename in one file) gets none of these three, not even the opening line or the closing summary: the evidence rule above is enough for it.
```

### 1.4 Verbatim `STYLE_RULES`
- `balanced`:
  `Shape: a one-line goal, then short sections only where useful: Context, Requirements, Constraints, Done when. Keep it compact; small requests stay small.`
- `concise`:
  `Shape: a tight, unambiguous prompt of at most four lines, each a single sentence of at most about 25 words (about 500 characters in all). The first line is the task; the lines after it say only what the agent could not work out from the project itself. Fix grammar and vagueness; remove filler. No sections or headings; add one open question only if it blocks the task. The last line names the one command that checks the change and asks for its output, in one sentence. Brevity wins here: apply the other rules in as few words as possible, and leave out reasons, assumptions, anything the project's rule files already say, files and search hints the agent can find itself, things to leave alone that the request did not mention, and the "Larger tasks" additions.`
- `detailed`:
  `Shape: a full spec with sections: Goal, Background, Requirements (numbered), Constraints / non-goals, Edge cases, Acceptance criteria, Deliverables. Be thorough but do not pad.`
- `bugfix`:
  `Shape: a bug-fix brief: Symptom (actual vs expected), Reproduction steps (if known), Suspected area (only if given), Investigation steps (find the root cause before changing code), Fix requirements (minimal change, no unrelated refactors; other problems found on the way are reported, not fixed), Verification (add or update a regression test, run the relevant tests).`
- `feature`:
  `Shape: a feature brief: Goal and user value, Behaviour / requirements, UI or API surface (if relevant), Constraints (match existing patterns, no new dependencies unless needed), Tests to add, Done when.`
- `refactor`:
  `Shape: a refactor brief: Target code, Motivation, Desired structure, Scope (inside the target code the agent may merge repeated code and reshape it as it sees fit; code outside it stays as it is), Hard constraint that behaviour must not change, Steps in small safe increments, Verification (existing tests pass; add tests first if coverage is missing).`
- `review`:
  `Shape: a code-review request: What to review (diff, branch or files), Focus areas (correctness, edge cases, security, performance, readability, tests), Output format (findings grouped by severity with file:line and a suggested fix). Tell the agent not to modify code unless asked.`
- `plan`:
  `Shape: ask the agent to plan before coding: first explore the relevant code and write a short step-by-step plan with risks and open questions, then wait for confirmation (or proceed if the plan is low-risk, say which). Include the goal and requirements.`
- `custom`:
  `Follow the custom instructions below for the shape and content of the prompt.`

### 1.5 `AGENT_HINTS` & `sddPhaseHint`
- `AGENT_HINTS` (matched in order against `agent`):
  1. `/claude/i`: `'Target is Claude Code: write sections as Markdown headings (do not mix in XML tags) and state the exact verification command. Leave how it plans and tracks the work to it.'`
  2. `/codex/i`: `'Target is OpenAI Codex CLI: prefer short imperative bullet points, explicit file paths and the exact test/lint command to run; avoid long prose.'`
  3. `/gemini/i`: `'Target is Gemini CLI: clear numbered steps, explicit file paths, and what to verify at the end.'`
  4. `/aider/i`: `'Target is Aider: name the files to add to the chat first, then the change; keep it concise.'`
  5. `/opencode|amp|cursor|droid|pi\b|qwen|kimi|goose|cline/i`: `'Target is a terminal coding agent: explicit file paths, clear steps, exact verification command.'`
- `sddPhaseHint(command, structureId)` (normalized `cmd` strips leading `/$@` and maps `[-_:]` -> `.`):
  - `structureId === 'spec' || /^(?:speckit\.)?specify$/.test(cmd) || /^openspec\.(?:proposal|new)$/.test(cmd)`:
    `'This prompt is for a specification phase (what and why): focus on user goals, user scenarios, functional behaviour, edge cases and measurable success criteria. Leave out internal implementation details—source file paths, symbol names, file edits, code structure and frameworks—even if they appear in the project context, unless the user explicitly named or constrained them.'`
  - `/^(?:speckit\.)?clarify$/.test(cmd)`:
    `'This prompt is for a clarification phase: focus on surfacing ambiguities, missing decisions and edge cases in the active specification before planning or coding.'`
  - `structureId === 'plan' || /^(?:speckit\.)?plan$/.test(cmd)`:
    `'This prompt is for a technical planning phase: ground the design in the project constitution, active specification, stack and architecture; cover affected areas, data or interface contracts, risks and verification.'`
  - `/^(?:speckit\.)?(?:tasks|implement|converge)$/.test(cmd) || /^openspec\.apply$/.test(cmd)`:
    `'This prompt drives task breakdown or implementation from an existing specification and plan: anchor it to the active spec, plan or tasks files in the project context, keep scope tied to the requested work, and state the exact verification command.'`
  - `/^(?:speckit\.)?constitution$/.test(cmd)`:
    `'This prompt defines or updates project-wide engineering principles: write concrete, verifiable constraints tailored to the project stack and conventions rather than vague slogans.'`

### 1.6 `buildSystemPrompt` Assembly Order
Joins non-empty `parts` with `'\n\n'`:
1. `BASE`
2. `shape`: if `structure?.sections` (non-empty after trim) -> `structureShape(sections)`:
   ```text
   Shape: write the prompt under exactly these headings, in this order:
   1. {section}
   ...
   Use the headings as given, translated into the output language when they are in another language. Add no other headings: put open questions or assumptions under the closest heading. Leave a heading out only when nothing in the request or the context belongs under it; never invent content to fill one.
   ```
   else `STYLE_RULES[style]`.
3. `agentHint(agent)` (if non-null).
4. Command/skill guidance:
   - If `activeCommand`: `` `The prompt invokes the agent command or skill \`${activeCommand}\`. Write only the argument text that follows it (do not repeat \`${activeCommand}\` itself, as it is prepended automatically), starting with a concise first line that reads naturally right after \`${activeCommand}\`. Follow any conventions shown for it in the project context.` ``
   - Else if `hasSkillsCatalog`: `'The project context lists installed skills and slash commands available to the agent. Treat them as capabilities the agent already has: do not spell out procedures a listed skill already covers, and name a command or skill only when the request directly asks for that workflow.'`
5. `sddPhaseHint(activeCommand, structure?.id)` (if non-null).
6. Language rule:
   - If `lang` resolved (from explicit `language` or `detectLanguage(requestForLang)`):
     `Write the final prompt in ${lang}.${lang === 'English' ? '' : ` The section names in the shape only say what each part holds: write the headings in ${lang} too.`} Keep code, identifiers, paths and error messages verbatim.`
   - Else (`auto` unresolved):
     If `plainlyNotEnglish(requestForLang)`:
       `Write the final prompt in the language the text inside <request> is written in, even when the project context is in another language. The section names in the shape are given in English only to say what each part holds: translate each of them into the language of the request, so that a prompt in another language than English has no English heading left. Keep code, identifiers, paths and error messages verbatim.`
     Else:
       `Write the final prompt in the language the text inside <request> is written in, even when the project context is in another language. The section names in the shape only say what each part holds: write the headings in that language too. Keep code, identifiers, paths and error messages verbatim.`
7. `Custom instructions from the user (follow them):\n${custom}` (if non-empty).
8. `Rules from the user (always follow them; they win over the shape above):\n${rules.map(r => `- ${r}`).join('\n')}` (if non-empty).

### 1.7 Lead Command Splitting, Restoration & Output Cleanup (`prompts.ts`)
- `splitLeadCommand(prompt, knownTriggers, listRead = false)`:
  - Matches `/^([/$@][A-Za-z][A-Za-z0-9._:-]{0,63})(?:(?:\s+)([\s\S]*))?$/` on `prompt.trim()`.
  - Checks `knownTriggers` (case-insensitive exact match OR normalized match `normalizeCmd`, with rules: `@` only matches `@`-triggers, non-`@` never matches `@`-triggers, `$` matching non-`$` trigger requires `SKILL_NAME = /^[a-z][a-z0-9-]*$/` so `$HOME` does not match `/home`).
  - If not in `knownTriggers`: returns `null` if `listRead` is `true` OR `prefix !== '/'`. If `listRead` is `false` and `prefix === '/'`, accepts only if `(TOOL_NAMESPACED || COLON_NAMESPACED) && !FILE_EXT`, where:
    - `TOOL_NAMESPACED = /^(?:speckit|openspec|bmad|ecc|impeccable)[._:-][a-z][a-z0-9._:-]*$/i`
    - `COLON_NAMESPACED = /^[A-Za-z][A-Za-z0-9_-]*:[A-Za-z][A-Za-z0-9._:-]*$/`
    - `FILE_EXT = /\.(?:ts|tsx|js|jsx|mjs|cjs|py|go|rs|java|kt|rb|php|cs|vue|svelte|css|scss|html|md|mdx|json|ya?ml|toml|sql|sh|ps1|txt|env|lock)$/i`
- `isBareCommand(prompt, knownTriggers)`: `true` if `/^[/$][A-Za-z][A-Za-z0-9._:-]{0,63}$/` OR `splitLeadCommand(trimmed, knownTriggers)?.rest === ''`. When `noFiles && isBareCommand`, worker returns prompt unchanged (`note.command_only`) without calling any model.
- `restoreLeadCommand(command, enhanced)`: strips duplicate leading `command` (case-insensitive) if model echoed it, then returns `${command} ${stripped}` (or `command` if empty).
- `cleanOutput(text)`: trims, removes `/^(here(?:'s| is)[^\n]*?(?:prompt|version)[^\n]*:)\s*\n/i`, unwraps single outer ```` ```[\w-]*\n([\s\S]*?)\n``` ````, removes outer `<request>`/`<prompt>`/`<final_prompt>` tags, trims.
- Terminal formatting (`terminalSafe`, `formatForTerminal`, `terminalChunks`):
  - `SEND_CHUNK = 4000`, `PASTE_START = '\u001b[200~'`, `PASTE_END = '\u001b[201~'`.
  - `terminalSafe`: converts `\r\n?` -> `\n`; drops control chars `code < 0x20` (except `\n` `0x0a` and `\t` `0x09`) and `0x7f..0x9f`.
  - `formatForTerminal`: `'single-line'` joins trimmed non-empty lines with `' '`; `'raw'` or single-line returns as-is; `'paste'` wraps multi-line in `PASTE_START...PASTE_END`.
  - `terminalChunks`: splits into chunks <= `4000`, preferring `\n` in last 40% (`cut >= limit * 0.6`), never splitting UTF-16 high surrogates (`0xd800..0xdbff`), keeping `PASTE_START` on first chunk and `PASTE_END` on last chunk.

---

## 2. Presets & Built-in Rules/Structures (`src/presets.ts`, `src/rules.ts`)

### 2.1 `PRESETS` (`src/presets.ts`)
| `id` | `label` | `provider` | `baseUrl` | `model` | `env` |
| --- | --- | --- | --- | --- | --- |
| `openai` | `OpenAI` | `openai` | `https://api.openai.com/v1` | `gpt-4.1-mini` | `OPENAI_API_KEY` |
| `anthropic` | `Anthropic` | `anthropic` | `https://api.anthropic.com` | `claude-haiku-4-5` | `ANTHROPIC_API_KEY` |
| `openrouter` | `OpenRouter` | `openai` | `https://openrouter.ai/api/v1` | `openai/gpt-4.1-mini` | `OPENROUTER_API_KEY` |
| `gemini` | `Google Gemini` | `openai` | `https://generativelanguage.googleapis.com/v1beta/openai` | `gemini-2.5-flash` | `GEMINI_API_KEY` |
| `groq` | `Groq` | `openai` | `https://api.groq.com/openai/v1` | `llama-3.3-70b-versatile` | `GROQ_API_KEY` |
| `deepseek` | `DeepSeek` | `openai` | `https://api.deepseek.com/v1` | `deepseek-chat` | `DEEPSEEK_API_KEY` |
| `mistral` | `Mistral` | `openai` | `https://api.mistral.ai/v1` | `mistral-small-latest` | `MISTRAL_API_KEY` |
| `ollama` | `Ollama (local)` | `openai` | `http://localhost:11434/v1` | `qwen2.5-coder` | `""` |
| `lmstudio` | `LM Studio (local)` | `openai` | `http://localhost:1234/v1` | `local-model` | `""` |
| `custom` | `Custom (OpenAI-compatible)` | `openai` | `""` | `""` | `""` |
| `claude-code` | `Claude Code (subscription)` | `cli` | `""` | `haiku` | `""` |
| `codex` | `Codex CLI (ChatGPT subscription)` | `cli` | `""` | `""` | `""` |
| `gemini-cli` | `Gemini CLI (Google account)` | `cli` | `""` | `""` | `""` |
| `custom-cli` | `Custom CLI (prompt on stdin)` | `cli` | `""` | `""` | `""` |

- `DEFAULT_MAX_TOKENS = 8000`
- `normalizeProfile`: `id` must match `/^[a-z0-9-]{1,40}$/`; `maxTokens` clamped `[128, 32000]` (rounded); `temperature` is explicitly stripped/dropped; `provider` forced to `'cli'` if preset is CLI, else `'anthropic'` or `'openai'`.

### 2.2 `BUILT_IN_STRUCTURES` & Rules Limits (`src/rules.ts`)
- Limits: `MAX_RULES = 1000`, `MAX_RULE_CHARS = 500`, `MAX_STRUCTURES = 20`, `MAX_SECTIONS = 12`, `SCOPE_CHARS = 200`, `PROJECT_SCOPE = 'project:'`.
- `BUILT_IN_STRUCTURES`:
  1. `brief` (`"Task brief"`): `['Goal', 'Background', 'Requirements', 'Constraints / out of scope', 'Edge cases', 'Acceptance criteria', 'Assumptions / questions']`
  2. `steps` (`"Steps"`): `['Goal', 'Steps', 'Verify']`
  3. `spec` (`"Feature spec (SDD)"`): `['Goal & user value', 'User scenarios', 'Functional requirements', 'Out of scope', 'Edge cases', 'Success criteria', 'Open questions']`
  4. `plan` (`"Technical plan (SDD)"`): `['Context & spec reference', 'Architecture & affected areas', 'Data & API contracts', 'Risks & mitigations', 'Verification plan']`
- Scope matching (`ruleApplies(rule, { workspace, project })`):
  - Empty `scope` (`""`): applies everywhere.
  - `scope.startsWith('project:')`: applies iff `project !== null && scope === projectScope(project)`.
  - Otherwise (legacy `< 2.6.5`): `scope === workspace`.

---

## 3. CLI Providers (`src/cli.ts`)

### 3.1 Binaries & Argument Validation
- `CLI_BINARIES`: `{ 'claude-code': 'claude', codex: 'codex', 'gemini-cli': 'gemini' }`
- `SAFE_TOKEN = /^[\w.:/=@+,-]{1,200}$/` (model names or custom args failing this are dropped).
- Windows `.cmd`/`.bat` shims run through `cmd.exe /d /s /c "..."` with `cmdQuote` rejecting `/["%^&|<>!\r\n]/`; process trees killed via `taskkill /pid <pid> /T /F` on Windows or `process.kill(-pid, 'SIGTERM')` on POSIX (`detached: true`).
- Always spawns in a freshly created empty temp dir (`mkdtemp(join(tmpdir(), 'enhance-prompt-'))`) so the CLI never discovers workspace files/hooks on its own, and removes it in `finally`.

### 3.2 Exact One-Shot CLI Commands (`cliArgs`)
- `INSTRUCTION = 'Follow the instructions in the input exactly and output only the final prompt.'`
- `NOT_THE_PROJECT`:
  `"You are running in an empty temporary folder that is not the user's project. What you know about your own working directory, whether it is a git repository, your platform, your shell or your tools says nothing about that project: never mention it and never rely on it. The agent that receives your prompt works inside the user's project and can read all of it."`
- **Stdin payload** (for all CLI kinds):
  ```text
  <instructions>
  {system}

  {NOT_THE_PROJECT}
  </instructions>

  {user}
  ```
- **Claude Code (`claude-code`)**:
  ```text
  claude -p --output-format text --tools "" --no-session-persistence --setting-sources "" --system-prompt "Follow the instructions in the input exactly and output only the final prompt." [--model <model>]
  ```
  (Reads stdout.)
- **Codex CLI (`codex`)**:
  ```text
  codex exec --skip-git-repo-check --ephemeral --sandbox read-only --ignore-rules --color never -o <cwd/last-message.txt> [-m <model>] [-i <imgPath> ...] -
  ```
  (Reads `outFile` `last-message.txt`, falling back to `stdout` if unreadable.)
- **Gemini CLI (`gemini-cli`)**:
  ```text
  gemini -p "Follow the instructions in the input exactly and output only the final prompt." [-m <model>]
  ```
  (Reads stdout.)
- **Custom CLI (`custom-cli`)**:
  Splits `customArgs` on `/\s+/`, keeps non-empty tokens matching `SAFE_TOKEN`.
- Output post-processing: strips `<think>[\s\S]*?<\/think>` and trims; throws `error.cli_empty` if empty.
- Non-zero exit classification: inspects last 3 lines of `err || out` (max `300` chars); if `/log ?in|auth|sign in|credential|unauthori[sz]ed|401/i` -> wraps with `error.cli_sign_in`; if `/limit|quota|429|rate/i` -> code `'rate_limited'`, else `'action_failed'`.

---

## 4. HTTP LLM Providers (`src/llm.ts`, `src/images.ts`)

### 4.1 URL Validation & Endpoints (`endpointUrl`, `isLocalUrl`)
- `isLocalUrl(url)`: hostname is `'localhost'`, `'127.0.0.1'`, `'::1'`, or `'[::1]'`.
- `endpointUrl(base, path)` (`path` is `'/chat/completions'` or `'/v1/messages'`):
  - Must parse as URL.
  - Protocol must be `'https:'`, OR `'http:'` when `isLocalUrl(base)` is `true` (otherwise `error.https_only`, code `'invalid_params'`).
  - Must NOT contain `username` or `password` (`error.key_in_url`, code `'invalid_params'`).
  - Clears `search` and `hash`; strips trailing slashes on `pathname` and appends `path`.

### 4.2 Request Headers & Bodies (`complete`)
- **No sampling parameters (`temperature`, `top_p`, `top_k`) are EVER sent.**
- API key check: throws `'invalid_params'` (`error.no_key` / `error.no_key_env`) if `!config.apiKey && !(config.provider === 'openai' && isLocalUrl(config.baseUrl))`.
- **Anthropic (`provider === 'anthropic'`)**:
  - Endpoint: `POST {baseUrl}/v1/messages`
  - Headers:
    - `'content-type': 'application/json'`
    - `'x-api-key': config.apiKey ?? ''`
    - `'anthropic-version': '2023-06-01'`
  - Body:
    ```json
    {
      "model": "<config.model>",
      "max_tokens": 8000,
      "system": "<system>",
      "messages": [
        {
          "role": "user",
          "content": "<user string OR [{type:'image', source:{type:'base64', media_type, data}}, ..., {type:'text', text: user}]>"
        }
      ]
    }
    ```
- **OpenAI-compatible (`provider === 'openai'`)**:
  - Endpoint: `POST {baseUrl}/chat/completions`
  - Headers:
    - `'content-type': 'application/json'`
    - `'authorization': 'Bearer <config.apiKey>'` (omitted if `apiKey` is null/empty for local URLs)
  - Token limit field (`tokenLimitField(baseUrl)`):
    - If `new URL(baseUrl).hostname === 'api.openai.com'` -> `'max_completion_tokens'`
    - Otherwise -> `'max_tokens'`
  - Body:
    ```json
    {
      "model": "<config.model>",
      "max_tokens|max_completion_tokens": 8000,
      "messages": [
        { "role": "system", "content": "<system>" },
        {
          "role": "user",
          "content": "<user string OR [{type:'text', text: user}, {type:'image_url', image_url:{url:'data:<type>;base64,<b64>'}}, ...]>"
        }
      ]
    }
    ```

### 4.3 Image Support Rules (`imageSupport` in `src/images.ts`)
- `anthropic` -> `'data'`
- `openai` -> `'data'` ONLY for presets `['openai', 'openrouter', 'gemini']`; `'none'` for all other OpenAI-compatible presets (Groq, DeepSeek, Mistral, Ollama, LM Studio, Custom).
- `cli` -> `'file'` ONLY for preset `'codex'` (passes `-i <path>`); `'none'` for `claude-code`, `gemini-cli`, `custom-cli`.
- Limits (`src/image-limits.ts`): `MAX_IMAGES = 4`, `MAX_IMAGE_BYTES = 5 MB`, `MAX_ATTACHMENT_BYTES = 10 MB`. Supported sniffed types: PNG, JPEG, GIF, WebP.

### 4.4 Response Parsing & Error Classification (`llm.ts`)
- Non-2xx HTTP: `status === 429` -> code `'rate_limited'`, else `'action_failed'`; parses JSON `error.message` / `error` / `message`, fallback `body.slice(0, 300) || statusText`.
- Non-JSON 2xx body (captive portal / empty): throws `LlmError` with code `'unavailable'` (considered transient).
- Anthropic refusal: `data.stop_reason === 'refusal'` -> throws `LlmError` (`error.refused`, code `'action_failed'`, non-transient).
- Cut-off detection: `anthropic && data.stop_reason === 'max_tokens'` OR `openai && data.choices[0].finish_reason === 'length'` -> throws `LlmError` (`error.cut_off`, code `'action_failed'`).
- Extracts text (joining `type === 'text'` parts for Anthropic; `choices[0].message.content` string or parts for OpenAI), strips `<think>[\s\S]*?<\/think>`, trims, throws `error.empty_answer` if empty.
- `isTransient(error)`: `true` iff `error instanceof LlmError` and (`code` is `'timeout' | 'unavailable' | 'rate_limited'` OR `status >= 500 || status === 408`).

---

## 5. Model Resolution & Fallback Chain (`src/models.ts`, `src/worker.ts`)

- **`effectiveBaseUrl(profile)`**: `profile.baseUrl || presetById(profile.preset).baseUrl`.
- **`effectiveModel(profile)`**:
  - If `profile.provider === 'cli'`: returns `profile.model` (so `''` stays `''`, passing NO `--model`/`-m` flag = "CLI default").
  - If API provider: returns `profile.model || presetById(profile.preset).model`.
- **`needsKey(profile)`**: `false` for `cli` or `openai` with `isLocalUrl(effectiveBaseUrl(profile))`; `true` otherwise.
- **`resolveKey(profile)`**:
  1. `cli` -> `{ key: null, source: 'subscription' }`
  2. Stored secret (`apiKey.<id>`) -> `{ key, source: 'secret' }`
  3. If `!needsKey` -> `{ key: null, source: 'not-needed' }`
  4. If `allowEnvKeys !== false` and `preset.env` is set in `process.env` -> `{ key, source: 'env' }`
  5. Else -> `{ key: null, source: 'none' }`
- **`envProfiles()`**: when user has 0 saved profiles and `allowEnvKeys !== false`, synthesizes enabled profiles (`id: 'env-${preset.id}'`) in `PRESETS` order for every preset whose `env` var is present.
- **`candidates(profiles, preferredId, fallback)`**:
  - Filters `profile.enabled`.
  - If `preferredId` is enabled, moves it to index `0`.
  - If `!fallback`, returns `.slice(0, 1)`.
- **`runChain` execution rules**:
  - Pre-scans `lastToRun` (the last profile that either `!needsKey` or has a key).
  - For each profile in `list`:
    - Stops if `signal.aborted` or `remaining <= 50` ms.
    - If `needsKey` and no key: records `{ ok: false, error: 'no API key', ms: 0 }`, continues to next profile (never wastes time).
    - Timeout `limit`: if `profile === lastToRun && totalMs !== undefined`, uses full `remaining`; else `Math.min(timeoutMs, remaining)` (default `timeoutSeconds = 60`).
    - On catch:
      - If timed out (`ranOut && !signal.aborted`), wraps as `LlmError(error.model_timeout, 'timeout')`.
      - Stops chain if `signal.aborted` OR (`fallbackOn === 'transient' && !isTransient(error)`).
      - Otherwise (`fallbackOn === 'any'` or transient error), continues to next profile.
- **Max-level AI File Picker (`pickFilesWithModel` in `worker.ts`)**:
  - Uses `selectorProfileId` (with fallback chain if `fallbackEnabled`) or falls back to the main `list`.
  - System prompt: `'You pick source files relevant to a coding task. Answer ONLY a JSON array of up to 8 file paths copied exactly from the list, most relevant first. No prose.'`
  - User message: `<task>\n${prompt}\n</task>\n<files>\n${tree.join('\n')}\n</files>` (up to 600 paths).
  - Timeout share: `Math.min(25_000, left() / 2)` (`RUN_LIMITS.pickerMs = 25_000`).
  - Parses first `[...]` JSON array match, keeps up to `8` strings existing in `files`.
