# PromptLens Context Gathering Specification (Fork Reference)

> Extracted verbatim from `playertwo1/orca-enhance-prompt` (`v2.9.0`, `src/context/*`, `src/prompts.ts`, `src/worker.ts`, `src/attachments.ts`, `src/images.ts`).
> Target usage: 100% faithful Rust port in `promptlens-core` (Phase P1.1) with zero regression.

---

## 1. The 5 Context Levels (`src/context/index.ts`, `src/presets.ts`)

| Level | Rank | Character Budget (`BUDGET`) | Relevant Files Cap (`RELEVANT_FILES`) | What is Gathered |
| --- | --- | --- | --- | --- |
| `off` | `0` | `0` | `0` | Nothing (returns empty `items`, `notes`, `root: null`, `capabilities: []`, `invokedCapability: null`). |
| `basic` | `1` | `1_000` | `0` | Workspace name/branch (`workspace`), target agent (`agent`), plus invoked personal skill if `allowPersonalSkills` and triggered. |
| `standard` | `2` | `12_000` | `0` | `basic` + project rules (`rules`, `spec`), unconditional modular rules, README digest, `extraFiles` ("Always include files"), capabilities catalog (`skills`), `stack`, repo `tree`. |
| `deep` | `3` | `28_000` | `6` | `standard` + branch specs (`spec`), `git` (`status`, `log`, `diff`), keyword-scored `file` snippets (up to 6), path-scoped modular rules (`rules`), recent editor `saved` files, recent `activity`. |
| `max` | `4` | `45_000` | `10` | `deep` with up to 10 keyword-scored files + up to 8 AI-picked files from tree (`pickFiles`, max 18 total files), longer `git:diff` (`9000` vs `5000`), target `terminal` output, and (if enabled) `agents` summary + `session` outputs. |

Notes:
- `atLeast(level, min)` compares `LEVEL_RANK[level] >= LEVEL_RANK[min]`.
- If `allowProjectFiles` is `false` and `atLeast(requested, 'standard')`, `allowedLevel` downgrades to `'basic'` and appends `note.project_files_off`.
- Static parts caching (`staticParts`): `STATIC_TTL_MS = 90_000` (90 s) for normal reads; `cachedStatic` keeps entries up to `STATIC_TTL_MS * 4` (`360_000` ms = 6 min), keyed by `(root, allowGit, excludePatterns)` so changing `allowGit` or `excludePatterns` never serves stale entries.

---

## 2. File Discovery, Path Filtering & Security (`src/context/files.ts`, `src/context/gitignore.ts`)

### 2.1 Directory Walk & Skipped Directories (`files.ts`)
- `WALK_SKIP`:
  `['.git', 'node_modules', '.orca', 'dist', 'build', 'out', 'target', '.next', '.nuxt', '.venv', 'venv', '__pycache__', '.cache', 'coverage', 'vendor', '.idea', '.vscode', '.turbo', '.svelte-kit', 'Pods']`
- `AGENT_DOTDIRS`:
  `['.claude', '.agents', '.codex', '.gemini', '.cursor', '.specify', '.openspec', '.github']`
- `LOCAL_AGENT_FILES`:
  `['CLAUDE.local.md', '.mcp.json']`
- `AGENT_WORKTREES = 'worktrees'` (ignored directly inside an `AGENT_DOTDIRS` folder so `.claude/worktrees/*` or `.codex/worktrees/*` are never treated as project files).
- `SKIP_IN_SKILLS`:
  `['references', 'scripts', 'assets', 'templates', 'examples', 'fixtures', 'data']` (skipped inside any `skills/` folder during `walkAgentDirs` so large skill reference folders do not exhaust the per-dotdir cap).

#### `walkFiles(root, maxFiles = 8000, maxDepth = 6, signal)` (fallback when not a git repo or `allowGit === false`)
- Traverses `root` starting at `depth = 0`, stopping at `out.length >= maxFiles` (`8000`) or `depth > maxDepth` (`6`).
- Reads `.gitignore` in each visited directory via `readText(root, "${prefix}.gitignore")` (respecting symlink confinement).
- Skips directories in `WALK_SKIP`, hidden directories (`name.startsWith('.')`) EXCEPT at `depth === 0` when `AGENT_DOTDIRS.has(name)`, and entries ignored by `ignoresEntry(ignore, path, isDir)`.
- Inside a root agent dir (`agentDir === true`), skips `worktrees`.

#### `walkAgentDirs(root, signal, perDirMax = 150, maxDepth = 4)`
- Scans each folder in `AGENT_DOTDIRS` in parallel with its own `perDirMax = 150` and `maxDepth = 4` (starting at `depth = 1`), plus checks `LOCAL_AGENT_FILES` at `root`.
- Skips `WALK_SKIP`, dotfiles/dotdirs, `worktrees` at `depth === 1`, and `SKIP_IN_SKILLS` (case-insensitive) when `inSkills === true` (`inSkills` turns true upon entering a directory named `skills`).
- Filters out any path matching `isSensitive(rel)`.
- Important separation in `staticParts`:
  - `listed` = `gitFiles(root)` (if git) or `walkFiles(root)`.
  - `files` (feeds `tree`, relevance search, AI picker, quoted files) = `listed` filtered by `!isSensitive && !isAgentConfig && !isPersonalNotes && allowed`.
  - `known` (feeds rules, capabilities, stack, MCP discovery) = deduplicated `[...listed, ...agentListed]` filtered by `!isSensitive && allowed`.
  - Result: gitignored `.claude/` / `.mcp.json` / `CLAUDE.local.md` are never listed in `tree` or quoted as files, while rules/skills/MCP server names inside them are still discovered.

### 2.2 `.gitignore` Parser (`gitignore.ts`)
- Reads per-directory `.gitignore` only (never `.git/info/exclude`, global ignore, or parent `.gitignore` above `root`).
- Case-insensitive matching (`new RegExp(..., 'i')`).
- Strips UTF-8 BOM (`^\uFEFF`), splits on `\r?\n`, trims unescaped trailing whitespace (`replace(/(\\\s)?\s*$/, '$1')`).
- Ignores empty lines and `#` comments (`\!` / `\#` escaped leading characters stay literal).
- Leading `!` marks `negated = true`; trailing `/` marks `folderOnly = true`.
- Anchored (`anchored = line.includes('/')` before stripping leading `/`):
  - Anchored: regex `^${source}$` against path relative to `.gitignore`'s `base`.
  - Unanchored: regex `^(?:.*/)?${source}$`.
- Wildcards in `globSource`:
  - `\` escapes next char (dangling `\` at EOL skips rule).
  - Standalone `**` (`/**` at end -> `.*`, `**/` or `/**/` -> `(?:.*/)?`, non-standalone `**` -> `[^/]*`).
  - `*` -> `[^/]*`, `?` -> `[^/]`.
  - `[...]` character class (supports `[!...]` and `[^...]`; POSIX classes `[:...]` return `null` and skip the rule).
- Resolution (`ignoresEntry` & `isIgnored`): deepest `.gitignore` file with a matching rule wins (iterating files from deepest to root, rules from last to first); nothing inside an already-ignored parent directory can be re-included by `!`.

### 2.3 Sensitive, Agent Config, Personal Notes, Binary & Exclude Filters (`files.ts`)
- **`isPersonalNotes(path)`**: `/(^|\/)CLAUDE\.local\.md$/i` — noticed for toolkit detection only; NEVER read (`readText` refuses it), never in `files`, never in `git status` or `git diff`.
- **`SENSITIVE_NAMES`** (globs, case-insensitive, matched against basename):
  - `.env*`, `*.env`
  - `*.pem`, `*.key`, `*.p12`, `*.pfx`, `*.p8`, `*.ppk`, `*.keystore`, `*.jks`, `keystore.properties`
  - `id_rsa*`, `id_dsa*`, `id_ecdsa*`, `id_ed25519*`
  - `.npmrc`, `.netrc`, `.pgpass`, `.pypirc`, `.htpasswd`, `kubeconfig`
  - `*.tfvars`, `*.tfvars.json`, `*.tfstate`, `*.tfstate.*`, `*service*account*.json`, `password*.txt`, `password*.csv`
  - For each `word` in `['secret', 'secrets', 'credential', 'credentials']`: `word`, `${word}[._-]*`, `*[._-]${word}`, `*[._-]${word}[._-]*`
- **`SENSITIVE_FOLDERS`** (matched anywhere in path via `(?:^|/)(?:secrets|\.ssh)/` case-insensitive): `['secrets', '.ssh']`.
- **`isSensitive(path)`**: true if basename matches `SENSITIVE_NAME` or full path matches `SENSITIVE_FOLDER`.
- **`isAgentConfig(path)`**:
  `/(^|\/)(?:\.?mcp(?:[._-][\w.-]*)?\.json|settings\.local\.json|\.(?:claude|gemini|codex|cursor)\/(?:settings\.json|config\.toml))$/i`
  Never in `files`, refused by `readText`, refused in `gitDiff`; only `readAgentConfig` may read it (strictly for `discoverMcpServers` server key names).
- **`isBinaryPath(path)`**:
  `/\.(png|jpe?g|gif|webp|ico|bmp|pdf|zip|gz|tgz|7z|rar|jar|exe|dll|so|dylib|wasm|woff2?|ttf|otf|mp[34]|mov|avi|bin|dat|db|sqlite)$/i`
- **Exclude patterns (`compileExcludes` / `compilePatterns`)**:
  - Default setting in `orca-plugin.json`:
    `dist/\nbuild/\nout/\ncoverage/\n*.lock\npackage-lock.json\npnpm-lock.yaml\n*.min.js\n*.map\n*.snap`
  - `OUTPUT_FOLDERS = new Set(['dist', 'build', 'out', 'coverage'])`: when `asExcludes = true` and a bare dir-only pattern matches one of those (e.g. `build/`), it becomes `^(?!(?:\.claude|\.agents|\.codex|\.gemini|\.cursor|\.specify|\.openspec|\.github)/)(?:.*/)?${escaped}/` so `.claude/skills/build/` is NOT excluded unless explicitly specified with `/`.
  - Patterns with `/` anchor at `^`; patterns without `/` match `(^|/)...`. `**/` -> `(?:.*/)?`, `**` -> `.*`, `*` -> `[^/]*`, `?` -> `[^/]`.
- **Confined File Reading (`readText` / `readConfined`)**:
  - Default `maxBytes = 200_000` (300,000 in `detectStack`).
  - Refuses `isSensitive`, `isAgentConfig`, `isPersonalNotes`, `isBinaryPath`, `path.includes('..')`.
  - Resolves `realpath(root)` and `realpath(full)`: refuses symlinks escaping `root` OR symlinks targeting a refused filename (e.g. `README.md -> .env`).
  - Rejects files containing NUL byte (`\u0000`).

### 2.4 Tree Summary & Snippets (`files.ts`)
- **`treeSummary(files, maxLines = 70)`**:
  - Counts files per depth-1 dir (`dir/`) and depth-2 subdir (`  dir/sub/`), plus top-level files sorted alphabetically.
  - Truncates at `70` lines, appending `\n…(${all.length - maxLines} more)`.
- **`snippet(text, hits, maxChars)`** (`maxChars` = `1400` at `deep`, `1800` at `max`):
  - If `hits.length === 0`: keeps first `40` lines (`0..39`).
  - Else: takes up to first `6` 1-based hit line numbers; for each `hit`, keeps `[max(0, hit - 5), min(lines.length, hit + 2))` (4 lines above, hit line, 2 lines below).
  - Formats each kept line as `${i + 1}: ${lines[i].slice(0, 240)}`.
  - Inserts `'…'` between non-contiguous line blocks. Stops adding lines if `size + line.length > maxChars`, appending `'…'`.

---

## 3. Secret Redaction (`src/context/secrets.ts`)

Two redaction strengths, plus file-type dispatch (`redactFile`):
- All replacements preserve newline counts (`masked = match => '[redacted]' + '\n'.repeat(match.split('\n').length - 1)`) so line numbers remain accurate.
- **Always redact BEFORE truncating/slicing** (`maskedStart`, `readSession`, `snippet`, `detectStack`, `readProjectRules`, `shortDescription`) so a secret spanning a cut boundary is never partially exposed.

### 3.1 Credential Format Patterns (`SECRET_PATTERNS` + `KEY_BLOCK` + `maskKeyTails`)
1. `KEY_BLOCK`: `/-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*?(?:-----END [A-Z ]*PRIVATE KEY-----|$)/g`
2. `maskKeyTails`: if `text.includes('PRIVATE KEY-----')`, scans line by line; when `KEY_END = /^[ \t]*[+-]?[ \t]*-----END [A-Z ]*PRIVATE KEY-----/` is found (at line index >= 1), walks upward while `KEY_LINE = /^[ \t]*[+-]?[ \t]*[A-Za-z0-9+/=]+\s*$/` matches, replacing the tail block with `[redacted]` and empty lines (preserving line count).
3. `DASHED_KEY`: `/\b(?:sk|pk|rk)-[A-Za-z0-9_-]{16,}/g`
   - In `redactSecrets`: replaced unconditionally.
   - In `redactCode`: replaced ONLY if `/\d/.test(match) && !continuesName(text, offset)`, where `continuesName` returns true if `before === '-'` and `earlier !== '\n' && earlier !== ':'` (so CSS classes like `--rk-colors-accentColor` or `my-sk-card` are preserved, while `-sk-...` in a removed diff line or `${KEY:-sk-...}` IS redacted) OR `/\w/.test(before)`.
4. `SECRET_PATTERNS` (replaced in both `redactSecrets` and `redactCode`):
   - `/\b(?:sk|pk|rk)_(?:live|test)_[A-Za-z0-9]{16,}/g` (Stripe)
   - `/\bgh[pousr]_[A-Za-z0-9]{20,}/g` (GitHub classic)
   - `/\bgithub_pat_[A-Za-z0-9_]{20,}/g` (GitHub fine-grained)
   - `/\bglpat-[A-Za-z0-9_-]{20,}/g` (GitLab)
   - `/\bnpm_[A-Za-z0-9]{36}\b/g` (npm)
   - `/\bAIza[0-9A-Za-z_-]{35}(?![\w-])/g` (Google API key)
   - `/\b(?:AKIA|ASIA)[0-9A-Z]{16}\b/g` (AWS access key)
   - `/\b(?:xox[abprs]|xapp)-[A-Za-z0-9-]{10,}/g` (Slack tokens)
   - `/\beyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}/g` (JWT)
   - `/\bhf_[A-Za-z0-9]{30,}\b/g` (Hugging Face)
   - `/\bxai-[A-Za-z0-9]{32,}/g` (xAI)
   - `/\bgsk_[A-Za-z0-9]{32,}/g` (Groq)
   - `/\bSG\.[A-Za-z0-9_-]{22}\.[A-Za-z0-9_-]{43}/g` (SendGrid)
   - `/\bwhsec_[A-Za-z0-9+/=]{24,}/g` (Stripe webhook)
   - `/\bdo[por]_v1_[a-f0-9]{64}\b/g` (DigitalOcean)
   - `/\b\d{8,10}:AA[A-Za-z0-9_-]{33}(?![\w-])/g` (Telegram bot)
   - `/\bhooks\.slack\.com\/services\/[A-Za-z0-9_/-]{20,}/g` (Slack webhook)

### 3.2 `redactSecrets(text)` (for terminal output, logs, command lines, and config files)
- `SECRET_WORD = '(?:(?:api|private|access|auth|encryption|signing)[_-]?key|token|secret|passw(?:or)?d|credential)'`
- `SECRET_NAME = '[A-Za-z0-9_]{0,80}' + SECRET_WORD + '[A-Za-z0-9_]{0,80}'`
- Exception helper `count(name, value)`: `/tokens\s*$/i.test(name) && /^\d+[\]})]*$/.test(value)` — preserves token counts like `max_tokens: 200000` or `--max-tokens 4096`.
- Additional replacements after `maskFormats(text.replace(DASHED_KEY, '[redacted]'))`:
  1. `URL_PASSWORD`: `/\b([a-z][a-z0-9+.-]{1,20}:\/\/[^\s:@/]*:)([^\s@/]+)(?=@)/gi` -> `$1[redacted]`
  2. `BEARER`: `/\b(Bearer[ \t]+)([A-Za-z0-9._~+/=-]{16,})/g` -> `$1[redacted]`
  3. `AUTH_HEADER`: `/\b(authorization["']?[ \t]*[:=][ \t]*["']?(?:[A-Za-z]+[ \t]+)?)([^\s"',;]{6,})/gi` -> `$1[redacted]`
  4. `ACCOUNT_KEY`: `/\b(AccountKey[ \t]*=[ \t]*)([^\s"',;]{6,})/gi` -> `$1[redacted]`
  5. `USER_FLAG`: `/((?:^|\s)(?:-u|--user|--proxy-user)[ =]+["']?[^\s:"']+:)([^\s"']+)/g` -> skips if `/^\d+$/.test(value)` (like `1000:1000`), else `${lead}[redacted]`
  6. `SECRET_FLAG`: `/(^|\s)(--?[A-Za-z0-9_-]{0,80}${SECRET_WORD}[A-Za-z0-9_-]{0,80}[ \t]+)(?!-)("[^"\n]{6,}"|'[^'\n]{6,}'|\S{6,})/gi` -> skips if `count(flag, value)`, else `${start}${flag}[redacted]`
  7. `SECRET_QUOTED`: `/\b(${SECRET_NAME})(["']?\s*[:=]\s*)(?:"([^"\n]{6,})"|'([^'\n]{6,})')/gi` -> skips if `count`, else `${name}${sep}${quote}[redacted]${quote}`
  8. `SECRET_ASSIGNMENT`: `/\b(${SECRET_NAME})(["']?\s*[:=]\s*["']?)([^\s"',;]{6,})/gi` -> skips if `count`, else `${name}${sep}[redacted]`

### 3.3 `redactCode(text)` & `redactFile(path, text)`
- `redactCode(text)`:
  - Runs filtered `DASHED_KEY`, then `maskFormats`, then `SECRET_LITERAL`:
    - `GIVEN = '(?:["\']?\\]?\\s*(?::\\s*[A-Za-z_][\\w.<>\\[\\]|? ]{0,40}?\\s*=|:=|=>|[:=])|["\']\\s*,|["\']?[\\])]{0,2}\\s*(?:\\?\\?|\\|\\||\\bor\\b))\\s*'`
    - `SECRET_LITERAL = /\b(${SECRET_NAME}${GIVEN})(["'`])([^"'\`\s]{12,})\2/gi`
    - Replaces value with `[redacted]` ONLY IF `/[A-Za-z]/.test(value) && /\d/.test(value) && !PLAIN_URL.test(value)`, where `PLAIN_URL = /^[a-z][a-z0-9+.-]*:\/\/[^@]*$/i`.
- `isConfigFile(path)` checks basename against:
  - `CONFIG_ENDING`: `/\.(?:ya?ml|properties|ini|conf|cfg|cnf|toml|env|sh|bash|zsh|ksh|fish|ps1|bat|cmd)$/i`
  - `CONFIG_NAME`: `/^(?:(?:[\w.-]+\.)?(?:dockerfile|containerfile)(?:\.[\w.-]+)?|\.[\w-]+rc|(?:npm|yarn|net|pypi|curl|wget)rc|\.?env(?:[._-](?:example|sample|template|dist|defaults?|local|dev|development|prod|production|stage|staging|test|ci|docker))*)$/i`
- `redactFile(path, text)`: runs `redactCode(text)`, and if `isConfigFile(path)`, also runs `redactSecrets(...)`.

---

## 4. Rules, Governance, README & Ecosystem (`instructions.ts`, `ecosystem.ts`)

### 4.1 Primary Rules, Spec Governance & Modular Rules (`instructions.ts`)
- `RULE_FILES` (ordered most specific first):
  `['AGENTS.md', 'CLAUDE.md', '.claude/CLAUDE.md', 'GEMINI.md', '.github/copilot-instructions.md', '.cursorrules', '.windsurfrules', '.clinerules', 'CONTRIBUTING.md']`
- `SPEC_RULE_FILES`:
  `['.specify/memory/constitution.md', 'openspec/config.yaml', 'openspec/project.md', '.openspec/config.yaml', '.openspec/project.md']`
- `isModularRule(file)`:
  - `.claude/rules/*.md` (case-insensitive ext)
  - `.cursor/rules/*.md` or `.mdc`
  - `.github/instructions/*.instructions.md`
- Limits & Budget (`readProjectRules` called with `budget = 9000` in `staticParts`):
  - `MAX_MODULAR_READS = 24` (sorted alphabetically)
  - `MAX_UNCONDITIONAL_MODULAR = 6`
  - `MAX_RULE_CHARS = 4000` (per primary rule / spec rule / extra file)
  - `MAX_MODULAR_CHARS = 1500` (per modular rule)
  - Frontmatter parsed via `parseFrontmatter`: if `alwaysApply: true` or globs contain `*`, `**`, or `**/*`, treated as unconditional; otherwise placed in `scopedRules` (for Deep/Max `matchScopedRules`, max `4` matched rules against `[...picked, ...changed]`).
  - Truncation marker: `CUT = '\n…(truncated)'`.
  - **Budget reservation**: `extraFiles` ("Always include files") come FIRST and have full `budget` limit. For non-extra rules, `half = Math.floor(budget / 6)` (`1500` out of `9000`), reserving up to `budget / 3` (`3000`) split between `spec` (`SPEC_RULE_FILES`) and unconditional modular rules (unused half of one transfers to the other).
- **README digest (`readmeDigest(text, max)`)**:
  - Matches `/^readme(\.md|\.rst|\.txt)?$/i` in `fileList`.
  - Only runs if `used < budget`, capped at `Math.min(3500, budget - used)`.
  - Keeps intro (before first heading + body under leading H1 `# `) stripped of HTML tags and Markdown images (`cap(..., Math.floor(max / 4))`), plus sections (`#{1,4}`) whose heading matches `/install|setup|getting started|usage|develop|test|build|run|contribut|architecture|structure|overview|stack|scripts|commands/i`.

### 4.2 Capabilities, Toolkits, MCP & Branch Specs (`ecosystem.ts`)
- **Capabilities discovery** (`MAX_CAPABILITY_READS = 60` per kind: `command`, `skill`, `agent`):
  - Skills (`kind: 'skill'`, trigger `/<name>`): `.claude/skills/` (priority 0), `.agents/skills/` (1), `.codex/skills/` (2), `.gemini/skills/` (3) matching `*/SKILL.md`.
  - Commands (`kind: 'command'`): `.claude/commands/**/*.md` (priority 0, trigger `/<colon-joined>`), `.codex/prompts/**/*.md` (priority 2, trigger `/prompts:<colon-joined>`), `.gemini/commands/**/*.{toml,md}` (priority 3, trigger `/<colon-joined>`). Skips `README.md`.
  - Subagents (`kind: 'agent'`): `.claude/agents/**/*.md` (priority 0, trigger `@<basename>`).
  - Deduplicated by `${kind}:${name.toLowerCase()}` (higher priority wins).
  - Catalog (`formatCapabilitiesCatalog(..., maxChars = 2400)`): groups under `Slash commands:`, `Installed skills:`, `Project subagents:`; line format `- ${trigger}: ${description}` (max `140` chars desc); appends `…(+${omitted} more)` if overflowing.
  - Personal skills (`allowPersonalSkills` opt-in, TTL `90_000` ms, `MAX_PERSONAL_READS = 400`, `maxDepth = 3` for commands): `~/.claude/{skills,commands,agents}`, `~/.agents/skills`, `~/.codex/{skills,prompts}`, `~/.gemini/{skills,commands}`. Project-local overrides personal of same `kind:name`.
  - **Progressive disclosure**: full body of an invoked leading command/skill/agent (`findInvokedCapability`) is read via `readCapabilityBody(..., 2500)` ONLY when triggered in `prompt`, producing item `skill:${path}` with note `why.invoked` (`"active command/skill"`).
- **MCP server names (`discoverMcpServers`)**:
  - Reads ONLY `Object.keys(parsed.mcpServers)` matching `/^[A-Za-z0-9._-]{1,60}$/` (sorted, max `20`) from `.mcp.json`, `.claude/settings.json`, `.claude/settings.local.json` via `readAgentConfig`. Never reads `env`, `headers`, `args`, `url`, `command`.
- **Branch specs (`findBranchSpecs(..., maxFiles = 4)`)** (Deep & Max):
  - Ignores generic branches: `['main', 'master', 'develop', 'dev', 'trunk', 'head', 'staging', 'production', 'prod']`.
  - Matches `branch` or its last `/`-segment against `specs/<slug>/<file>`, `openspec/changes/<slug>/<file>`, `.openspec/changes/<slug>/<file>` in priority order: `['spec.md', 'proposal.md', 'plan.md', 'design.md', 'tasks.md', 'data-model.md', 'research.md']`.
  - Content masked with `redactCode` and capped at `1800` chars (`\n…(truncated)`), item id `spec:${path}`, kind `spec`, why `why.branch_spec` (`"branch spec"`).

---

## 5. Stack Detection (`src/context/stack.ts`)

Checks root-level manifests (`!file.includes('/')`; `readText(root, name, 300_000)`) and `fileList` entries:
1. `package.json`: detects `packageManager` or lockfile (`pnpm-lock.yaml` -> `pnpm`, `yarn.lock` -> `yarn`, `bun.lockb`/`bun.lock` -> `bun`, else `npm`), project name, `(monorepo workspaces)` if `pkg.workspaces`, first `30` `dependencies + devDependencies`, first `25` `scripts` (each value run through `redactSecrets` then truncated at `120` chars).
2. `tsconfig.json` -> `'TypeScript (tsconfig.json)'`; `deno.json`/`deno.jsonc` -> `'Deno project'`.
3. `pyproject.toml` (with `uv.lock` -> `(uv)` / `poetry.lock` -> `(poetry)`): extracts sections `project`, `tool.poetry`, `tool.pytest.ini_options`, `project.scripts` (max `15` lines each, `redactSecrets` per line). Else `requirements.txt`: first `25` package names (after `redactSecrets` per line).
4. `go.mod`: first `3` lines (`redactSecrets`, joined with `' | '`) + `' (test: go test ./...)'`.
5. `Cargo.toml`: `'Rust (cargo build / cargo test)'` + `[package]` (max `6` lines) + `[dependencies]` (max `20` lines), `redactSecrets` per line.
6. Presence checks: `pom.xml` -> `'Java/Maven (mvn test)'`, `build.gradle`/`build.gradle.kts` -> `'Gradle (./gradlew test)'`, `composer.json` -> `'PHP/Composer'`, `Gemfile` -> `'Ruby/Bundler'`, `*.csproj`/`*.sln` -> `'.NET (dotnet build / dotnet test)'`, `pubspec.yaml` -> `'Dart/Flutter (flutter test)'`, `Dockerfile`/`docker-compose.yml`/`compose.yaml` -> `'Docker present'`.
7. `Makefile` / `justfile` / `Justfile`: up to `25` targets matching `/^([A-Za-z0-9_.-]+):(?!=)/gm` (excluding `.`-prefixed).
8. `.github/workflows/*` (first `5`): `'CI workflows: ...'`.
9. `discoverMcpServers`: `'MCP servers configured: ...'`.

---

## 6. Git Context (`src/context/git.ts`)

All `git` invocations run with `execFile` (no shell), prefix flags `['-c', 'core.quotepath=off', '-c', 'color.ui=never', '-c', 'core.fsmonitor=false']`, env `GIT_OPTIONAL_LOCKS=0`, `GIT_TERMINAL_PROMPT=0`, default timeout `4000` ms, default `maxBuffer = 2_000_000`.
- `isGitRepo`: `rev-parse --is-inside-work-tree` (timeout `2000` ms).
- `gitFiles`: `ls-files -co --exclude-standard` (`maxBuffer = 16_000_000`, timeout `6000` ms, max `50_000` files).
- `SAFE_PATHSPECS`: `['.']` + `:(exclude,glob,icase)**/${name}` for all `SENSITIVE_NAMES` + `:(exclude,glob,icase)**/${folder}/**` for `SENSITIVE_FOLDERS` + `:(exclude,glob)**/${lock}` for `LOCKFILES` (`['*.lock', '*.lockb', '*.lockfile', '*-lock.json', '*-lock.yaml', '*-lock.yml', '*.lock.json', '*.lock.hcl', 'npm-shrinkwrap.json', 'go.sum']`) + `':(exclude,glob)**/*.min.*'` + `':(exclude,glob)**/*.map'`.
- `gitStatus`: `status --porcelain=v1 -b --untracked-files=normal`. Filters out lines referencing `isSensitive`, `isPersonalNotes`, or `excludePatterns`; keeps `## ${branchLine}` + up to `60` status lines (`git:status`).
- `gitLog`: `log -n6 --no-merges --pretty=format:%h %s (%cr)` (`git:log`).
- `gitDiff`:
  1. Runs `diff HEAD --name-status -z -M -- .`.
  2. Parses renames/copies (`^[RC]` takes 2 paths); if ANY side matches `isSensitive`, `isAgentConfig`, or `!allow(path)`, adds ALL sides to `refused`.
  3. If `refused.size > 300` (`MAX_DIFF_EXCLUSIONS`), aborts diff (`null`) to prevent leak.
  4. Runs `diff HEAD -M --stat=100 -- ...pathspecs` and `diff HEAD -M -U2 --no-ext-diff -- ...pathspecs` (`maxBuffer = 4_000_000`).
  5. `maxChars` = `5000` at `deep`, `9000` at `max`.
  6. `redactDiff` splits on `/^(?=diff --git )/m` and runs `redactFile(bPath, part)` per file. If truncated, uses `maskedStart(diff, maxChars)` (takes `maxChars + 2000`, trims unfinished last line/word, redacts whole, slices to `maxChars`) + `'\n…(diff truncated)'`.
- `gitGrepCount`: `grep -c -I -i -F --untracked --exclude-standard -e <word> -- ...SAFE_PATHSPECS` (timeout `5000` ms, `maxBuffer = 4_000_000`).
- `gitGrep`: `grep -n -I -i -F --untracked --exclude-standard` for up to `12` keywords against literal paths (`maxLines = 600`, max `20` line numbers per file, timeout `5000` ms).

---

## 7. Relevance Scoring (`src/context/relevance.ts`, `src/context/index.ts`)

### 7.1 Keyword Extraction (`weightedKeywords(prompt, max = 12)`)
Normalizes prompt with `NFC`. Lowercases keys; drops words with `length < 3`, in `STOP` (EN + VI stop words), or pure digits (`/^\d+$/`). Deduplicates keeping `Math.max` weight.

Weights:
- **Weight `5`** (factor `1.0`):
  - Backtick spans `` `([^`]{2,80})` ``
  - File paths matching `[LETTERS@.-]*[/\\][LETTERS@./\\-]+` (normalized `/` without `./`; also adds basename with weight `4`)
  - Dotted identifiers (`foo.bar.baz`, 1..4 dots) not ending in known file extensions
  - Explicit filenames with known code/config extensions (`\.(ts|tsx|js|jsx|py|go|rs|java|kt|rb|php|cs|vue|svelte|css|scss|md|json|yaml|yml|toml|sql)`)
- **Weight `4`** (factor `1.0`):
  - Path basenames
  - CamelCase or snake_case identifiers (`/[a-z][A-Z]|_|^[A-Z][a-z]+[A-Z]/`); splits parts on `(?=[A-Z])|_` and adds parts with weight `2`
- **Weight `2`** (factor `0.6`):
  - Identifier sub-parts
  - Single words with `length >= 6` (both ASCII and accented Latin words)
- **Weight `1`** (factor `0.35`):
  - Single words with `length` 3..5

Sorted by `weight DESC, word.length DESC`, sliced to `max = 12`.
Grep targets in `dynamicParts`: `weighted.filter(e => e.word.length >= 4).slice(0, 8)`.

### 7.2 Content & Path Scoring (`contentScores`, `scoreFiles`)
- **`keywordFactor(weight)`**: `weight >= 4 ? 1 : weight >= 2 ? 0.6 : 0.35`.
- **`contentScores(perWord, totalFiles, weights)`**:
  - For each keyword's grep counts map (`df = counts.size`):
  - Ignores if `df === 0 || df > Math.max(20, totalFiles * 0.05)` (>5% of files and >20 files).
  - `idf = Math.log((totalFiles + 1) / (df + 1))`
  - Adds `k * idf * (1 + Math.log(count))` per file.
- **`scoreFiles(files, keywordList, content, changed, promptMentionsTests)`**:
  - Candidate pool in `dynamicParts` skips binary files, already-included rule/spec/skill files, and prose files (`/\.(md|mdx|rst|txt)$/i`) outside `SPEC_OR_DOC` (`/^(?:docs|specs|openspec|\.openspec|\.specify\/memory|_bmad-output)\//i`).
  - `promptMentionsTests = /\btest|spec|kiểm thử/i.test(prompt)`.
  - Per-keyword path score (first matching condition only, using lowercase `path`, `name` = basename, `stem` = basename without last extension):
    - `word.includes('/') && lower.endsWith(word)`: `+12`
    - `name === word`: `+10 * k`
    - `stem === word`: `+8 * k`
    - `stem.includes(word)`: `+4 * k`
    - `lower.includes('/' + word + '/') || lower.startsWith(word + '/')`: `+3 * k`
    - `lower.includes(word)`: `+1 * k`
  - Adds `Math.min(24, content.get(path) ?? 0)`.
  - If `changed.has(path)` (git status changed paths + recent editor `saved` files): `score += score > 0 ? 4 : 1.5`.
  - Drops if `score <= 0`.
  - Multipliers:
    - If `LOW_VALUE` (`/(^|\/)(test-fixtures|fixtures|__snapshots__|snapshots|migrations|generated|locales?|i18n)\//i`): `score *= 0.4`.
    - If `TEST_FILE` (`(\.|_)(test|spec)\.|(^|\/)tests?\//i`) and `!promptMentionsTests`: `score *= 0.6`.
  - Sorted by `score DESC, path.length ASC`.
  - Takes top `RELEVANT_FILES[level]` (`6` for `deep`, `10` for `max`).
- **Max-level AI File Picker (`pickFiles` in `worker.ts`)**:
  - Skipped if `tree` item is excluded (`options.exclude.has('tree')`).
  - Shortlist: deduplicated `[...scored.slice(0, 150).map(s => s.path), ...files].slice(0, 600)`.
  - Up to `8` paths returned by model that exist in `files` and aren't already in `picked` are appended with `why.ai` (`"picked by AI"`).

---

## 8. Terminal, Other Agents & Activity (`agents.ts`, `activity.ts`)

- **Target Terminal** (`max` only, if `allowTerminal !== false`, `terminalId` set, `terminalLines > 0` [default `100`, max `400`], not excluded):
  - Joins non-empty `trimEnd()` lines, masks with `redactSecrets(...)`. Item id `terminal`, label `"Recent output: ${title}"`.
- **Other Agents** (`max` only, if `allowOtherAgents === true`):
  - Defaults: `MAX_SESSIONS = 4` (clamped 1..8), `SESSION_LINES = 80` (clamped 10..300).
  - Sorted by state (`working: 0, blocked: 1, waiting: 2, done: 3`), then `stateStartedAt DESC`.
  - Summary item `agents`: `- ${agent ?? 'agent'} · ${title ?? terminalId} · ${state} for ${since}`.
  - Per-agent session item `session:${terminalId}`: reads `maxLines`, masks with `redactSecrets` BEFORE `.slice(-lines)`, caps at `sessionChars(lines) = lines <= 80 ? 2500 : Math.min(8000, lines * 32)` (prepends `'…\n'` if cut).
- **Recent Agent Activity** (`deep` & `max`, if `allowAgentActivity === true`):
  - Keeps last `MAX_ENTRIES = 60` entries per workspace within `KEEP_MS = 45 * 60_000` (45 min). Target string masked with `redactSecrets` and capped at `160` chars. Item id `activity`.
- **Recent Editor Saves** (`deep` & `max`, if `allowEditorSaves === true`):
  - Up to `20` newest relative paths within `45` min (excluding sensitive and `excludePatterns`); added to `changed` set (boosting relevance) and emitted as item `saved` (`- ${path}`).

---

## 9. Budget Fitting & Serialized Context Block Format (`index.ts`, `prompts.ts`, `images.ts`)

### 9.1 Priority & Budget Trimming (`fitBudget(items, budget)`)
Items are sorted stably by `priority[item.kind] ?? 9`:
```text
0: workspace, agent
1: skill, rules
2: spec, stack
3: skills, file
4: git
5: terminal
6: tree
7: activity, saved
8: agents
9: session
```
For each item in sorted order:
- If `used >= budget`: stop (`break`).
- If `used + entry.chars <= budget`: keep whole item, `used += entry.chars`.
- Else if `budget - used > 400`:
  - If `entry.kind === 'terminal' || entry.kind === 'session'` (keep newest lines at the end):
    `newest = entry.content.slice(-(budget - used))`
    `content = "…(trimmed to fit)\n" + newest.slice(newest.indexOf('\n') + 1)`
  - Else (keep start):
    `content = entry.content.slice(0, budget - used) + "\n…(trimmed to fit)"`
  - Sets `note = 'trimmed'` (`why.trimmed`), `chars = content.length`, `used = budget`.
- Else (remaining room <= 400): item is dropped.

Note on Attached Files (`src/attachments.ts`, `src/worker.ts`):
- Text attachments (non-image, no NUL bytes, max `10 MB` file, max `20_000` chars excerpt via `excerpt()` keeping 60% head / 40% tail with `\n…(${cut} characters left out)…\n`) are masked via `redactFile` (for `CODE_FILE`) or `redactSecrets`, and prepended BEFORE `gathered.items` (`[...attachedTexts, ...gathered.items]`) unless excluded by `attach:<id>/<name>`.

### 9.2 Exact Wire Format of Assembled User Message (`prompts.ts`, `images.ts`, `worker.ts`)

Attribute escaping (`escapeAttr`): `"` -> `&quot;`, `<` -> `&lt;`, `>` -> `&gt;`, `&` -> `&amp;`.
Content escaping (`asMaterial`, anti-prompt-injection): replaces `/<(?=\/?(?:item|project_context|request)\b)/gi` with `&lt;` (preserving all ordinary code `<T>`, `<div>`, etc.).

```xml
<project_context>
<item kind="{kind}" label="{escapeAttr(label)}" note="{escapeAttr(note)}">
{asMaterial(content)}
</item>

<item kind="{kind}" label="{escapeAttr(label)}">
{asMaterial(content)}
</item>
</project_context>

<request>
{promptForModel.trim()}
</request>

Rewrite the request above into the final prompt.

<attached_images>
1. {path} ({name}, {megabytes(bytes)})
</attached_images>

<attached_files>
1. {path}
</attached_files>
```

Rules for optional blocks:
- `<project_context>...</project_context>` is omitted completely when `context` is empty (so `buildUserMessage` starts directly with `<request>`).
- `note="..."` attribute on `<item>` is omitted when `block.note` is undefined/empty.
- `<attached_images>` is omitted when `images.length === 0`.
- `<attached_files>` is omitted when `otherFiles.length === 0` (`otherFiles` = attached paths not in `images`).
- Multiple top-level sections (`buildUserMessage`, `imagesBlock`, `<attached_files>`) are joined with `\n\n`.
