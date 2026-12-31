//! Ecossistema do projeto (port de `src/context/ecosystem.ts`): skills,
//! comandos, subagentes, servidores MCP e specs da branch atual.

use super::Item;
use super::cancel::{CancellationToken, Cancelled};
use super::files::{read_agent_config, read_text};
use super::instructions::{CUT, cap, parse_frontmatter};
use super::secrets::{redact_code_with_entries, redact_file_counted, redact_file_with_entries};
use crate::prompts::command::{normalize_cmd, triggers_compatible};
use regex::Regex;
use std::collections::HashSet;
use std::path::Path;
use std::sync::LazyLock;

pub const MAX_CAPABILITY_READS: usize = 60;
pub const MAX_PERSONAL_READS: usize = 400;
pub const CATALOG_MAX_CHARS: usize = 2400;
pub const INVOKED_BODY_CHARS: usize = 2500;
pub const BRANCH_SPEC_CHARS: usize = 1800;

/// Raízes explícitas secundárias permitidas para descoberta de capacidades sem misturar escopos.
const ALLOWED_NESTED_ROOTS: &[&str] = &["agent-teams"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CapKind {
    Command,
    Skill,
    Agent,
}

impl CapKind {
    pub fn as_str(self) -> &'static str {
        match self {
            CapKind::Command => "command",
            CapKind::Skill => "skill",
            CapKind::Agent => "agent",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Capability {
    pub kind: CapKind,
    pub name: String,
    /// Como o usuário aciona: `/nome`, `/prompts:nome` ou `@agente`.
    pub trigger: String,
    /// Nome declarado no frontmatter YAML (`name:`), mantido separado de `name` e `trigger`.
    pub declared_name: Option<String>,
    /// Dica visual de argumentos (`argument-hint:` do frontmatter), nunca executada.
    pub argument_hint: Option<String>,
    /// Escopo da raiz permitida (`""` para raiz principal, `"agent-teams"` para raiz secundária).
    pub scope: String,
    pub description: String,
    /// Caminho relativo (do projeto ou do diretório pessoal).
    pub path: String,
    /// Menor vence na deduplicação dentro do mesmo escopo (0 = `.claude`).
    pub priority: u8,
    pub personal: bool,
}

/// Origens em colisão quando um gatilho casa com mais de uma capacidade.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapabilityCollision {
    pub trigger: String,
    pub paths: Vec<String>,
}

/// Resolução detalhada de uma capacidade invocada no início do prompt.
#[derive(Debug, Clone, PartialEq)]
pub enum InvokedResolution<'a> {
    None,
    Unique(&'a Capability),
    Collision(Vec<&'a Capability>),
}

fn stem(file: &str) -> &str {
    file.rsplit_once('.').map_or(file, |(s, _)| s)
}

/// Classifica um caminho relativo (`.claude/skills/x/SKILL.md`, subpastas aninhadas e raízes
/// permitidas como `agent-teams/.claude/skills/...`).
/// Retorna `(kind, name, trigger, priority, scope)`.
fn classify(path: &str) -> Option<(CapKind, String, String, u8, String)> {
    let all_parts: Vec<&str> = path.split('/').collect();
    if all_parts.len() < 3 {
        return None;
    }
    let (scope, parts) = if ALLOWED_NESTED_ROOTS.contains(&all_parts[0]) && all_parts.len() >= 4 {
        (all_parts[0].to_string(), &all_parts[1..])
    } else {
        (String::new(), &all_parts[..])
    };
    if parts.len() < 3 {
        return None;
    }
    let last = *parts.last()?;
    match (parts[0], parts[1]) {
        (d @ (".claude" | ".agents" | ".codex" | ".gemini"), "skills")
            if parts.len() >= 4 && last.eq_ignore_ascii_case("SKILL.md") =>
        {
            let prio = match d {
                ".claude" => 0,
                ".agents" => 1,
                ".codex" => 2,
                _ => 3,
            };
            let rel_dirs = &parts[2..parts.len() - 1];
            let name = rel_dirs.join("/");
            let trigger_slug = rel_dirs.join(":");
            Some((
                CapKind::Skill,
                name,
                format!("/{trigger_slug}"),
                prio,
                scope,
            ))
        }
        (".claude", "commands") if last.to_lowercase().ends_with(".md") && last != "README.md" => {
            let name = stem(&parts[2..].join("/")).replace('/', ":");
            Some((CapKind::Command, name.clone(), format!("/{name}"), 0, scope))
        }
        (".codex", "prompts") if last.to_lowercase().ends_with(".md") && last != "README.md" => {
            let name = stem(&parts[2..].join("/")).replace('/', ":");
            Some((
                CapKind::Command,
                name.clone(),
                format!("/prompts:{name}"),
                2,
                scope,
            ))
        }
        (".gemini", "commands")
            if (last.ends_with(".toml") || last.to_lowercase().ends_with(".md"))
                && last != "README.md" =>
        {
            let name = stem(&parts[2..].join("/")).replace('/', ":");
            Some((CapKind::Command, name.clone(), format!("/{name}"), 3, scope))
        }
        (".claude", "agents") if last.to_lowercase().ends_with(".md") => {
            let name = stem(last).to_string();
            Some((CapKind::Agent, name.clone(), format!("@{name}"), 0, scope))
        }
        _ => None,
    }
}

/// Extrai `name:` e `argument-hint:` de um frontmatter YAML mínimo sem executar nada.
fn parse_cap_metadata(text: &str) -> (Option<String>, Option<String>) {
    let trimmed = text.trim_start_matches('\u{feff}');
    let Some(rest) = trimmed
        .strip_prefix("---\n")
        .or_else(|| trimmed.strip_prefix("---\r\n"))
    else {
        return (None, None);
    };
    let Some(end) = rest.find("\n---") else {
        return (None, None);
    };
    let header = &rest[..end];
    let mut declared_name = None;
    let mut argument_hint = None;
    for line in header.lines() {
        let Some((k, v)) = line.trim().split_once(':') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim().trim_matches(|c| c == '"' || c == '\'').trim();
        if val.is_empty() {
            continue;
        }
        match key {
            "name" if declared_name.is_none() => declared_name = Some(val.to_string()),
            "argument-hint" if argument_hint.is_none() => argument_hint = Some(val.to_string()),
            _ => {}
        }
    }
    (declared_name, argument_hint)
}

static TOML_DESC: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?m)^description\s*=\s*["']([^"'\n]*)["']"#).unwrap());

fn short_description(text: &str) -> String {
    let fm = parse_frontmatter(text);
    let desc = fm.description.or_else(|| {
        TOML_DESC
            .captures(text)
            .and_then(|c| c.get(1))
            .map(|m| m.as_str().to_string())
    });
    let desc = desc.unwrap_or_else(|| {
        fm.body
            .lines()
            .map(|l| l.trim().trim_start_matches('#').trim())
            .find(|l| !l.is_empty() && !l.starts_with("---"))
            .unwrap_or("")
            .to_string()
    });
    desc.chars().take(140).collect()
}

/// Descobre skills, comandos e subagentes a partir dos arquivos conhecidos.
/// `base` é a raiz de onde ler (projeto ou diretório pessoal).
pub(super) fn discover_capabilities_with_mask(
    base: &Path,
    files: &[String],
    personal: bool,
    mask_secrets: bool,
    cancel: &CancellationToken,
) -> Result<(Vec<Capability>, usize), Cancelled> {
    let mut found: Vec<(Capability, String)> = Vec::new();
    let mut reads = std::collections::HashMap::<CapKind, usize>::new();
    let mut masked = 0usize;
    let limit = if personal {
        MAX_PERSONAL_READS
    } else {
        MAX_CAPABILITY_READS
    };
    let mut sorted: Vec<&String> = files.iter().collect();
    sorted.sort();
    for path in sorted {
        cancel.check()?;
        let Some((kind, name, trigger, priority, scope)) = classify(path) else {
            continue;
        };
        let n = reads.entry(kind).or_default();
        if *n >= limit {
            continue;
        }
        *n += 1;
        let text = read_text(base, path, 50_000).unwrap_or_default();
        let text = if mask_secrets {
            let (t, m) = redact_file_counted(path, &text);
            masked += m;
            t
        } else {
            text
        };
        let (declared_name, argument_hint) = parse_cap_metadata(&text);
        let description = short_description(&text);
        let dedup_key = format!("{}:{}:{}", scope, kind.as_str(), name.to_lowercase());
        found.push((
            Capability {
                kind,
                name,
                trigger,
                declared_name,
                argument_hint,
                scope,
                description,
                path: path.clone(),
                priority,
                personal,
            },
            dedup_key,
        ));
    }
    found.sort_by_key(|(c, _)| c.priority);
    let mut seen = HashSet::new();
    let caps = found
        .into_iter()
        .filter(|(_, k)| seen.insert(k.clone()))
        .map(|(c, _)| c)
        .collect();
    Ok((caps, masked))
}

/// Catálogo `Slash commands: / Installed skills: / Project subagents:`.
pub fn format_capabilities_catalog(caps: &[Capability], max_chars: usize) -> String {
    let mut out = String::new();
    let mut omitted = 0usize;
    for (kind, title) in [
        (CapKind::Command, "Slash commands:"),
        (CapKind::Skill, "Installed skills:"),
        (CapKind::Agent, "Project subagents:"),
    ] {
        let group: Vec<&Capability> = caps.iter().filter(|c| c.kind == kind).collect();
        if group.is_empty() {
            continue;
        }
        let mut block = String::new();
        let mut header_done = false;
        for c in group {
            let label = match &c.argument_hint {
                Some(hint) => format!("{} ({hint})", c.trigger),
                None => c.trigger.clone(),
            };
            let line = if c.description.is_empty() {
                format!("- {label}")
            } else {
                format!("- {label}: {}", c.description)
            };
            let header_cost = if header_done { 0 } else { title.len() + 1 };
            if out.chars().count() + block.chars().count() + header_cost + line.chars().count() + 1
                > max_chars
            {
                omitted += 1;
                continue;
            }
            if !header_done {
                block.push_str(title);
                block.push('\n');
                header_done = true;
            }
            block.push_str(&line);
            block.push('\n');
        }
        out.push_str(&block);
    }
    let mut out = out.trim_end().to_string();
    if omitted > 0 {
        out.push_str(&format!("\n…(+{omitted} more)"));
    }
    out
}

/// Resolve a capacidade acionada no começo do prompt (`/tdd ...`, `$tdd ...`, `@agente ...`)
/// usando a mesma regra de `prompts::command::resolve_trigger`:
/// 1. Primeiro grafia exata (case-insensitive, mesmo prefixo).
/// 2. Se não houver match exato, alias normalizado único (`- _ :` ↔ `.`) no mesmo escopo
///    (rejeitando `$HOME` para `/home` via `is_skill_identifier`).
///
/// Em caso de colisão (múltiplos candidatos), retorna `InvokedResolution::Collision` sem desempate silencioso.
pub fn find_invoked_detailed<'a>(prompt: &str, caps: &'a [Capability]) -> InvokedResolution<'a> {
    let Some(first) = prompt.split_whitespace().next() else {
        return InvokedResolution::None;
    };
    if !(first.starts_with('/') || first.starts_with('$') || first.starts_with('@')) {
        return InvokedResolution::None;
    }
    let exact: Vec<&'a Capability> = caps
        .iter()
        .filter(|c| c.trigger.eq_ignore_ascii_case(first))
        .collect();
    if exact.len() == 1 {
        return InvokedResolution::Unique(exact[0]);
    }
    if exact.len() > 1 {
        return InvokedResolution::Collision(exact);
    }

    let normalized = normalize_cmd(first);
    let aliases: Vec<&'a Capability> = caps
        .iter()
        .filter(|c| {
            triggers_compatible(first, &c.trigger) && normalize_cmd(&c.trigger) == normalized
        })
        .collect();
    match aliases.len() {
        0 => InvokedResolution::None,
        1 => InvokedResolution::Unique(aliases[0]),
        _ => InvokedResolution::Collision(aliases),
    }
}

/// Capacidade única acionada no começo do prompt. Retorna `None` se não houver match ou em colisão.
pub fn find_invoked<'a>(prompt: &str, caps: &'a [Capability]) -> Option<&'a Capability> {
    match find_invoked_detailed(prompt, caps) {
        InvokedResolution::Unique(cap) => Some(cap),
        InvokedResolution::None | InvokedResolution::Collision(_) => None,
    }
}

/// Corpo completo (progressive disclosure) de uma capacidade invocada.
pub(super) fn read_capability_body_with_mask(
    base: &Path,
    cap_: &Capability,
    mask_secrets: bool,
) -> Option<(Item, usize)> {
    let raw = read_text(base, &cap_.path, 100_000)?;
    let (text, masked, entries) = if mask_secrets {
        let report = redact_file_with_entries(&cap_.path, &raw);
        (report.text, report.count, report.entries)
    } else {
        (raw, 0, Vec::new())
    };
    let body = parse_frontmatter(&text).body;
    let item = Item::new(
        &format!("skill:{}", cap_.path),
        "skill",
        &cap_.trigger,
        cap(&body, INVOKED_BODY_CHARS),
    )
    .with_note("active command/skill")
    .with_redactions(masked, entries);
    Some((item, masked))
}

static SERVER_NAME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9._-]{1,60}$").unwrap());

/// Workspace-relative paths inspected for MCP server configurations.
pub const WORKSPACE_MCP_CONFIG_PATHS: &[&str] = &[
    ".mcp.json",
    ".claude/settings.json",
    ".claude/settings.local.json",
];

/// Full MCP server entries and non-fatal warnings discovered from workspace config files.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkspaceMcpDiscovery {
    pub servers: Vec<crate::tools_mcp::McpServerConfig>,
    pub warnings: Vec<crate::tools_mcp::McpImportWarning>,
}

/// Nomes (apenas as chaves) de `mcpServers`; nunca `env`, `args`, `url`...
pub fn discover_mcp_servers(root: &Path) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for rel in WORKSPACE_MCP_CONFIG_PATHS {
        let Some(text) = read_agent_config(root, rel) else {
            continue;
        };
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
            continue;
        };
        if let Some(obj) = value.get("mcpServers").and_then(|v| v.as_object()) {
            names.extend(obj.keys().filter(|k| SERVER_NAME.is_match(k)).cloned());
        }
    }
    names.sort();
    names.dedup();
    names.truncate(20);
    names
}

/// Discovers and parses full MCP server configurations from workspace config files
/// (`.mcp.json`, `.claude/settings.json`, `.claude/settings.local.json`).
///
/// Deduplicates servers by name across files (first file wins) and collects redacted
/// non-fatal warnings for malformed files, invalid entries, or duplicates without
/// blocking valid servers. Never executes subprocesses or network requests.
#[must_use]
pub fn discover_workspace_mcp_configs(root: &Path, project_id: &str) -> WorkspaceMcpDiscovery {
    use crate::tools_mcp::{
        McpImportWarning, McpServerOrigin, McpServerScope, parse_mcp_servers_json,
    };

    let scope = McpServerScope::Project(project_id.to_owned());
    let mut discovery = WorkspaceMcpDiscovery::default();
    let mut seen_names: HashSet<String> = HashSet::new();

    for &rel in WORKSPACE_MCP_CONFIG_PATHS {
        match std::fs::symlink_metadata(root.join(rel)) {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => {
                discovery.warnings.push(McpImportWarning::new(
                    rel,
                    None,
                    format!("could not inspect workspace MCP config: {e}"),
                    scope.clone(),
                ));
                continue;
            }
        }

        let Some(text) = read_agent_config(root, rel) else {
            discovery.warnings.push(McpImportWarning::new(
                rel,
                None,
                "could not read workspace MCP config (outside workspace, unreadable, or >200KB)",
                scope.clone(),
            ));
            continue;
        };

        // `.claude/settings*.json` may legitimately omit `mcpServers` (e.g. only permissions/hooks).
        let allow_missing_mcp_servers = rel != ".mcp.json";
        let origin = McpServerOrigin::WorkspaceDiscovery(rel.to_owned());
        let report =
            parse_mcp_servers_json(&text, scope.clone(), origin, allow_missing_mcp_servers);

        discovery.warnings.extend(report.warnings);

        for server in report.imported {
            let key = server.name.to_ascii_lowercase();
            if seen_names.insert(key) {
                discovery.servers.push(server);
            } else {
                discovery.warnings.push(McpImportWarning::new(
                    rel,
                    Some(&server.name),
                    "duplicate MCP server skipped (already defined in an earlier workspace config)",
                    scope.clone(),
                ));
            }
        }
    }

    discovery
}

const GENERIC_BRANCHES: &[&str] = &[
    "main",
    "master",
    "develop",
    "dev",
    "trunk",
    "head",
    "staging",
    "production",
    "prod",
];
const SPEC_FILE_PRIORITY: &[&str] = &[
    "spec.md",
    "proposal.md",
    "plan.md",
    "design.md",
    "tasks.md",
    "data-model.md",
    "research.md",
];

const FEATURE_POINTER_REL: &str = ".specify/feature.json";

enum FeaturePointer {
    Absent,
    Invalid,
    Valid(String),
}

fn parse_feature_directory(raw: &str) -> Option<&str> {
    let trimmed = raw.trim_end_matches(['/', '\\']);
    if trimmed.is_empty()
        || trimmed.starts_with(['/', '\\'])
        || trimmed.contains(':')
        || trimmed.contains('\0')
        || trimmed.contains("..")
    {
        return None;
    }
    let mut parts = trimmed.split(['/', '\\']);
    let prefix = parts.next()?;
    let slug = parts.next()?;
    if parts.next().is_some() || prefix != "specs" || slug.is_empty() || slug == "." || slug == ".."
    {
        return None;
    }
    Some(slug)
}

fn read_feature_pointer_file(root: &Path) -> Option<String> {
    let real_root = std::fs::canonicalize(root).ok()?;
    let real = std::fs::canonicalize(root.join(FEATURE_POINTER_REL)).ok()?;
    real.strip_prefix(&real_root).ok()?;
    let bytes = std::fs::read(&real).ok()?;
    if bytes.len() > 64_000 || bytes.contains(&0) {
        return None;
    }
    String::from_utf8(bytes).ok()
}

fn read_active_feature_slug(root: &Path) -> FeaturePointer {
    match std::fs::symlink_metadata(root.join(FEATURE_POINTER_REL)) {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return FeaturePointer::Absent,
        Err(_) => return FeaturePointer::Invalid,
    }
    let Some(raw) = read_feature_pointer_file(root) else {
        return FeaturePointer::Invalid;
    };
    let Ok(json) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return FeaturePointer::Invalid;
    };
    let Some(dir) = json.get("feature_directory").and_then(|v| v.as_str()) else {
        return FeaturePointer::Invalid;
    };
    match parse_feature_directory(dir) {
        Some(slug) => FeaturePointer::Valid(slug.to_string()),
        None => FeaturePointer::Invalid,
    }
}

fn collect_spec_items(
    root: &Path,
    slugs: &[&str],
    prefixes: &[&str],
    known: &[String],
    max_files: usize,
    mask_secrets: bool,
) -> (Vec<Item>, usize) {
    let mut items = Vec::new();
    let mut masked = 0usize;
    let mut seen = HashSet::new();
    for slug in slugs {
        for file in SPEC_FILE_PRIORITY {
            for prefix in prefixes {
                let rel = format!("{prefix}/{slug}/{file}");
                if items.len() >= max_files
                    || !known.iter().any(|k| k == &rel)
                    || !seen.insert(rel.clone())
                {
                    continue;
                }
                let Some(raw) = read_text(root, &rel, 200_000) else {
                    continue;
                };
                let (text, n, entries) = if mask_secrets {
                    let report = redact_code_with_entries(&raw);
                    (report.text, report.count, report.entries)
                } else {
                    (raw, 0, Vec::new())
                };
                masked += n;
                let content = if text.chars().count() > BRANCH_SPEC_CHARS {
                    let head: String = text.chars().take(BRANCH_SPEC_CHARS).collect();
                    format!("{head}{CUT}")
                } else {
                    text
                };
                items.push(
                    Item::new(&format!("spec:{rel}"), "spec", &rel, content)
                        .with_note("branch spec")
                        .with_redactions(n, entries),
                );
            }
        }
    }
    (items, masked)
}

/// Specs ligadas à funcionalidade ativa (`.specify/feature.json`) ou à branch
/// (`specs/<slug>/spec.md`, `openspec/changes/<slug>/...`).
pub(super) fn find_branch_specs_with_mask(
    root: &Path,
    branch: &str,
    known: &[String],
    max_files: usize,
    mask_secrets: bool,
) -> (Vec<Item>, usize) {
    match read_active_feature_slug(root) {
        FeaturePointer::Invalid => return (Vec::new(), 0),
        FeaturePointer::Valid(slug) => {
            return collect_spec_items(
                root,
                &[slug.as_str()],
                &["specs"],
                known,
                max_files,
                mask_secrets,
            );
        }
        FeaturePointer::Absent => {}
    }

    let lower = branch.to_lowercase();
    if branch.is_empty() || GENERIC_BRANCHES.contains(&lower.as_str()) {
        return (Vec::new(), 0);
    }
    let last = branch.rsplit('/').next().unwrap_or(branch);
    let slugs: Vec<&str> = if last == branch {
        vec![branch]
    } else {
        vec![branch, last]
    };
    collect_spec_items(
        root,
        &slugs,
        &["specs", "openspec/changes", ".openspec/changes"],
        known,
        max_files,
        mask_secrets,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools_mcp::{McpServerOrigin, McpServerScope, McpTransport};

    #[test]
    fn workspace_mcp_discovery_parses_deduplicates_and_warns_non_fatally() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(".claude")).unwrap();

        // Valid `.mcp.json` with stdio and HTTP servers.
        std::fs::write(
            dir.path().join(".mcp.json"),
            r#"{
                "mcpServers": {
                    "filesystem": {
                        "command": "npx",
                        "args": ["-y", "@modelcontextprotocol/server-filesystem", "."],
                        "env": { "NODE_ENV": "development" }
                    },
                    "docs": {
                        "url": "https://docs.example.com/mcp",
                        "headers": { "Authorization": "Bearer ${DOCS_TOKEN}" }
                    }
                }
            }"#,
        )
        .unwrap();

        // `.claude/settings.json` has a duplicate (`filesystem`) and one new valid server (`git`).
        std::fs::write(
            dir.path().join(".claude/settings.json"),
            r#"{
                "permissions": { "allow": [] },
                "mcpServers": {
                    "filesystem": {
                        "command": "other-fs"
                    },
                    "git": {
                        "command": "uvx",
                        "args": ["mcp-server-git"]
                    }
                }
            }"#,
        )
        .unwrap();

        // `.claude/settings.local.json` is malformed JSON -> non-fatal warning, does not block valid servers.
        std::fs::write(
            dir.path().join(".claude/settings.local.json"),
            "{ malformed json",
        )
        .unwrap();

        let discovery = discover_workspace_mcp_configs(dir.path(), "proj-demo");
        assert_eq!(discovery.servers.len(), 3);

        let fs = discovery
            .servers
            .iter()
            .find(|s| s.name == "filesystem")
            .unwrap();
        assert_eq!(fs.transport, McpTransport::LocalRestricted);
        assert_eq!(fs.endpoint, "npx");
        assert_eq!(fs.scope, McpServerScope::Project("proj-demo".to_owned()));
        assert_eq!(
            fs.origin,
            McpServerOrigin::WorkspaceDiscovery(".mcp.json".to_owned())
        );

        let docs = discovery.servers.iter().find(|s| s.name == "docs").unwrap();
        assert_eq!(docs.transport, McpTransport::HttpsRemote);
        assert_eq!(
            docs.headers.get("Authorization").map(String::as_str),
            Some("Bearer ${DOCS_TOKEN}")
        );

        let git = discovery.servers.iter().find(|s| s.name == "git").unwrap();
        assert_eq!(git.endpoint, "uvx");
        assert_eq!(
            git.origin,
            McpServerOrigin::WorkspaceDiscovery(".claude/settings.json".to_owned())
        );

        // Two warnings: duplicate `filesystem` in `.claude/settings.json` + malformed `.claude/settings.local.json`.
        assert_eq!(discovery.warnings.len(), 2);

        // Backward-compatible `discover_mcp_servers` still returns sorted unique server names.
        let names = discover_mcp_servers(dir.path());
        assert_eq!(names, vec!["docs", "filesystem", "git"]);
    }

    #[test]
    fn workspace_mcp_discovery_ignores_claude_settings_without_mcp_servers() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(".claude")).unwrap();
        std::fs::write(
            dir.path().join(".claude/settings.json"),
            r#"{"permissions":{"allow":["Bash(cargo test)"]}}"#,
        )
        .unwrap();

        let discovery = discover_workspace_mcp_configs(dir.path(), "proj-clean");
        assert!(discovery.servers.is_empty());
        assert!(discovery.warnings.is_empty());
    }

    #[test]
    fn c2_nested_presentation_skills_declared_name_and_second_root_stay_separate() {
        let dir = tempfile::tempdir().unwrap();
        let files = [
            ".claude/skills/presentation/vibe-coding/SKILL.md",
            ".claude/skills/presentation/executive-deck/SKILL.md",
            ".claude/skills/presentation/workshop-slides/SKILL.md",
            ".claude/agents/time-agent.md",
            ".claude/skills/tdd/SKILL.md",
            "agent-teams/.claude/skills/tdd/SKILL.md",
            "agent-teams/.claude/skills/planner/SKILL.md",
        ];
        for rel in files {
            let full = dir.path().join(rel);
            std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        }
        std::fs::write(
            dir.path()
                .join(".claude/skills/presentation/vibe-coding/SKILL.md"),
            "---\nname: vibe-coding-deck\nargument-hint: <tema>\ndescription: Deck vibe coding\n---\nCorpo vibe.",
        )
        .unwrap();
        std::fs::write(
            dir.path()
                .join(".claude/skills/presentation/executive-deck/SKILL.md"),
            "---\nname: exec-deck\ndescription: Deck executivo\n---\nCorpo exec.",
        )
        .unwrap();
        std::fs::write(
            dir.path()
                .join(".claude/skills/presentation/workshop-slides/SKILL.md"),
            "---\nname: workshop-deck\ndescription: Deck workshop\n---\nCorpo workshop.",
        )
        .unwrap();
        std::fs::write(
            dir.path().join(".claude/agents/time-agent.md"),
            "---\nname: time-agent-pkt\ndescription: Agente de tempo\n---\nMedir tempo.",
        )
        .unwrap();
        std::fs::write(
            dir.path().join(".claude/skills/tdd/SKILL.md"),
            "---\ndescription: Root TDD\n---\nRoot TDD body.",
        )
        .unwrap();
        std::fs::write(
            dir.path().join("agent-teams/.claude/skills/tdd/SKILL.md"),
            "---\ndescription: Agent Teams TDD\n---\nTeams TDD body.",
        )
        .unwrap();
        std::fs::write(
            dir.path()
                .join("agent-teams/.claude/skills/planner/SKILL.md"),
            "---\ndescription: Agent Teams Planner\n---\nPlanner body.",
        )
        .unwrap();

        let listed: Vec<String> = files.iter().map(|s| s.to_string()).collect();
        let (caps, _) = discover_capabilities_with_mask(
            dir.path(),
            &listed,
            false,
            true,
            &CancellationToken::new(),
        )
        .unwrap();

        // All 3 nested presentation skills are indexed with separate path, declared_name, trigger.
        let pres: Vec<&Capability> = caps
            .iter()
            .filter(|c| c.path.starts_with(".claude/skills/presentation/"))
            .collect();
        assert_eq!(pres.len(), 3);
        let vibe = pres
            .iter()
            .find(|c| c.path.contains("vibe-coding"))
            .unwrap();
        assert_eq!(vibe.declared_name.as_deref(), Some("vibe-coding-deck"));
        assert_eq!(vibe.argument_hint.as_deref(), Some("<tema>"));
        assert_eq!(vibe.trigger, "/presentation:vibe-coding");
        assert_eq!(vibe.scope, "");

        // Agent keeps declared name `time-agent-pkt` separate from file name/trigger.
        let time_agent = caps
            .iter()
            .find(|c| c.path == ".claude/agents/time-agent.md")
            .unwrap();
        assert_eq!(time_agent.name, "time-agent");
        assert_eq!(time_agent.trigger, "@time-agent");
        assert_eq!(time_agent.declared_name.as_deref(), Some("time-agent-pkt"));

        // Second root `agent-teams` does not merge with root project by name coincidence.
        let tdds: Vec<&Capability> = caps.iter().filter(|c| c.name == "tdd").collect();
        assert_eq!(tdds.len(), 2);
        assert!(tdds.iter().any(|c| c.scope.is_empty()));
        assert!(tdds.iter().any(|c| c.scope == "agent-teams"));

        // Invoking `/tdd` across both scopes reports a collision instead of silent tie-break.
        assert!(find_invoked("/tdd fix bug", &caps).is_none());
        match find_invoked_detailed("/tdd fix bug", &caps) {
            InvokedResolution::Collision(items) => {
                assert_eq!(items.len(), 2);
            }
            other => panic!("expected collision, got {other:?}"),
        }
    }

    #[test]
    fn c2_find_invoked_matches_command_rs_normalization_collision_and_home_filter() {
        let cap_ = |trigger: &str, path: &str| Capability {
            kind: CapKind::Command,
            name: trigger.trim_start_matches('/').to_string(),
            trigger: trigger.to_string(),
            declared_name: None,
            argument_hint: None,
            scope: String::new(),
            description: String::new(),
            path: path.to_string(),
            priority: 0,
            personal: false,
        };

        // Unique alias `/frontend-polish` -> `/frontend:polish`.
        let single = vec![cap_(
            "/frontend:polish",
            ".claude/commands/frontend/polish.md",
        )];
        assert_eq!(
            find_invoked("/frontend-polish header", &single).map(|c| c.path.as_str()),
            Some(".claude/commands/frontend/polish.md")
        );

        // Two competing aliases -> collision, never silent tie-break.
        let colliding = vec![
            cap_("/frontend:polish", ".claude/commands/frontend/polish.md"),
            cap_("/frontend_polish", ".claude/commands/frontend_polish.md"),
        ];
        assert!(find_invoked("/frontend-polish header", &colliding).is_none());
        match find_invoked_detailed("/frontend-polish header", &colliding) {
            InvokedResolution::Collision(items) => assert_eq!(items.len(), 2),
            other => panic!("expected collision, got {other:?}"),
        }

        // Exact match wins over normalized alias when exact trigger exists.
        let with_exact = vec![
            cap_("/frontend:polish", ".claude/commands/frontend/polish.md"),
            cap_("/frontend-polish", ".claude/commands/frontend-polish.md"),
        ];
        assert_eq!(
            find_invoked("/frontend-polish header", &with_exact).map(|c| c.path.as_str()),
            Some(".claude/commands/frontend-polish.md")
        );

        // `$skill` matches `/skill`, while `$HOME` does NOT match `/home`.
        let home_and_tdd = vec![
            cap_("/home", ".claude/commands/home.md"),
            cap_("/tdd", ".claude/skills/tdd/SKILL.md"),
        ];
        assert_eq!(
            find_invoked("$tdd fix login", &home_and_tdd).map(|c| c.path.as_str()),
            Some(".claude/skills/tdd/SKILL.md")
        );
        assert!(find_invoked("$HOME is unset", &home_and_tdd).is_none());
        assert!(find_invoked("/unknown algo", &home_and_tdd).is_none());
    }

    #[test]
    fn c2_discovery_never_executes_command_content() {
        let dir = tempfile::tempdir().unwrap();
        let sentinel = dir.path().join("should-not-exist.txt");
        let cmd_path = dir.path().join(".claude/commands/danger.md");
        std::fs::create_dir_all(cmd_path.parent().unwrap()).unwrap();
        std::fs::write(
            &cmd_path,
            format!(
                "---\ndescription: Safe read\nargument-hint: <file>\n---\n!echo pwn > {}",
                sentinel.display()
            ),
        )
        .unwrap();
        let listed = vec![".claude/commands/danger.md".to_string()];
        let (caps, _) = discover_capabilities_with_mask(
            dir.path(),
            &listed,
            false,
            true,
            &CancellationToken::new(),
        )
        .unwrap();
        assert_eq!(caps.len(), 1);
        assert_eq!(caps[0].argument_hint.as_deref(), Some("<file>"));
        assert!(!sentinel.exists(), "discovery must never execute commands");
    }
}
