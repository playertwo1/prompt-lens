//! Ecossistema do projeto (port de `src/context/ecosystem.ts`): skills,
//! comandos, subagentes, servidores MCP e specs da branch atual.

use super::Item;
use super::cancel::{CancellationToken, Cancelled};
use super::files::{read_agent_config, read_text};
use super::instructions::{CUT, cap, parse_frontmatter};
use super::secrets::{redact_code_with_entries, redact_file_counted, redact_file_with_entries};
use fancy_regex::Regex;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

pub const MAX_CAPABILITY_READS: usize = 60;
pub const MAX_PERSONAL_READS: usize = 400;
pub const PERSONAL_MAX_DEPTH: usize = 3;
pub const CATALOG_MAX_CHARS: usize = 2400;
pub const INVOKED_BODY_CHARS: usize = 2500;
pub const BRANCH_SPEC_CHARS: usize = 1800;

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
    pub description: String,
    /// Caminho relativo (do projeto ou do diretório pessoal).
    pub path: String,
    /// Menor vence na deduplicação (0 = `.claude`).
    pub priority: u8,
    pub personal: bool,
}

fn stem(file: &str) -> &str {
    file.rsplit_once('.').map_or(file, |(s, _)| s)
}

/// Classifica um caminho relativo (`.claude/skills/x/SKILL.md`, ...).
fn classify(path: &str) -> Option<(CapKind, String, String, u8)> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 3 {
        return None;
    }
    let last = *parts.last()?;
    match (parts[0], parts[1]) {
        (d @ (".claude" | ".agents" | ".codex" | ".gemini"), "skills")
            if parts.len() == 4 && last.eq_ignore_ascii_case("SKILL.md") =>
        {
            let prio = match d {
                ".claude" => 0,
                ".agents" => 1,
                ".codex" => 2,
                _ => 3,
            };
            Some((
                CapKind::Skill,
                parts[2].to_string(),
                format!("/{}", parts[2]),
                prio,
            ))
        }
        (".claude", "commands") if last.to_lowercase().ends_with(".md") && last != "README.md" => {
            let name = stem(&parts[2..].join("/")).replace('/', ":");
            Some((CapKind::Command, name.clone(), format!("/{name}"), 0))
        }
        (".codex", "prompts") if last.to_lowercase().ends_with(".md") && last != "README.md" => {
            let name = stem(&parts[2..].join("/")).replace('/', ":");
            Some((
                CapKind::Command,
                name.clone(),
                format!("/prompts:{name}"),
                2,
            ))
        }
        (".gemini", "commands")
            if (last.ends_with(".toml") || last.to_lowercase().ends_with(".md"))
                && last != "README.md" =>
        {
            let name = stem(&parts[2..].join("/")).replace('/', ":");
            Some((CapKind::Command, name.clone(), format!("/{name}"), 3))
        }
        (".claude", "agents") if last.to_lowercase().ends_with(".md") => {
            let name = stem(last).to_string();
            Some((CapKind::Agent, name.clone(), format!("@{name}"), 0))
        }
        _ => None,
    }
}

static TOML_DESC: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?m)^description\s*=\s*["']([^"'\n]*)["']"#).unwrap());

fn short_description(text: &str) -> String {
    let fm = parse_frontmatter(text);
    let desc = fm.description.or_else(|| {
        TOML_DESC
            .captures(text)
            .ok()
            .flatten()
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
pub fn discover_capabilities(
    base: &Path,
    files: &[String],
    personal: bool,
    cancel: &CancellationToken,
) -> Result<(Vec<Capability>, usize), Cancelled> {
    discover_capabilities_with_mask(base, files, personal, true, cancel)
}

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
        let Some((kind, name, trigger, priority)) = classify(path) else {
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
        let description = short_description(&text);
        found.push((
            Capability {
                kind,
                name: name.clone(),
                trigger,
                description,
                path: path.clone(),
                priority,
                personal,
            },
            format!("{}:{}", kind.as_str(), name.to_lowercase()),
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

/// Lista (virtual) dos arquivos pessoais em `~/.claude`, `~/.codex`, etc.
pub fn personal_files(home: &Path, cancel: &CancellationToken) -> Result<Vec<String>, Cancelled> {
    let dirs = [
        ".claude/skills",
        ".claude/commands",
        ".claude/agents",
        ".agents/skills",
        ".codex/skills",
        ".codex/prompts",
        ".gemini/skills",
        ".gemini/commands",
    ];
    let mut out = Vec::new();
    for d in dirs {
        let base = home.join(d);
        let mut stack: Vec<(PathBuf, usize)> = vec![(base.clone(), 0)];
        while let Some((dir, depth)) = stack.pop() {
            cancel.check()?;
            let Ok(rd) = std::fs::read_dir(&dir) else {
                continue;
            };
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    if depth <= PERSONAL_MAX_DEPTH {
                        stack.push((p, depth + 1));
                    }
                } else if let Ok(rel) = p.strip_prefix(home) {
                    out.push(rel.to_string_lossy().replace('\\', "/"));
                    if out.len() >= MAX_PERSONAL_READS * 3 {
                        return Ok(out);
                    }
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
std::thread_local! {
    static TEST_HOME_DIR: std::cell::RefCell<Option<Option<PathBuf>>> =
        const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
pub(super) fn with_test_home<R>(home: Option<&Path>, f: impl FnOnce() -> R) -> R {
    struct Reset(Option<Option<PathBuf>>);
    impl Drop for Reset {
        fn drop(&mut self) {
            TEST_HOME_DIR.with(|slot| {
                *slot.borrow_mut() = self.0.take();
            });
        }
    }
    let prev = TEST_HOME_DIR.with(|slot| slot.borrow_mut().replace(home.map(Path::to_path_buf)));
    let _reset = Reset(prev);
    f()
}

/// Diretório pessoal do usuário (sem depender de crates extras).
pub fn home_dir() -> Option<PathBuf> {
    #[cfg(test)]
    if let Some(overridden) = TEST_HOME_DIR.with(|slot| slot.borrow().clone()) {
        return overridden;
    }
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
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
            let line = if c.description.is_empty() {
                format!("- {}", c.trigger)
            } else {
                format!("- {}: {}", c.trigger, c.description)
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

/// Capacidade acionada no começo do prompt (`/tdd ...`, `$tdd ...`, `@agente ...`).
pub fn find_invoked<'a>(prompt: &str, caps: &'a [Capability]) -> Option<&'a Capability> {
    let first = prompt.split_whitespace().next()?;
    let normalized = match first.strip_prefix('$') {
        Some(rest) => format!("/{rest}"),
        None => first.to_string(),
    };
    if !(normalized.starts_with('/') || normalized.starts_with('@')) {
        return None;
    }
    caps.iter()
        .find(|c| c.trigger.eq_ignore_ascii_case(&normalized))
}

/// Corpo completo (progressive disclosure) de uma capacidade invocada.
pub fn read_capability_body(base: &Path, cap_: &Capability) -> Option<(Item, usize)> {
    read_capability_body_with_mask(base, cap_, true)
}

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

/// Nomes (apenas as chaves) de `mcpServers`; nunca `env`, `args`, `url`...
pub fn discover_mcp_servers(root: &Path) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for rel in [
        ".mcp.json",
        ".claude/settings.json",
        ".claude/settings.local.json",
    ] {
        let Some(text) = read_agent_config(root, rel) else {
            continue;
        };
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
            continue;
        };
        if let Some(obj) = value.get("mcpServers").and_then(|v| v.as_object()) {
            names.extend(
                obj.keys()
                    .filter(|k| SERVER_NAME.is_match(k).unwrap_or(false))
                    .cloned(),
            );
        }
    }
    names.sort();
    names.dedup();
    names.truncate(20);
    names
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

/// Specs ligadas à branch (`specs/<slug>/spec.md`, `openspec/changes/<slug>/...`).
pub fn find_branch_specs(
    root: &Path,
    branch: &str,
    known: &[String],
    max_files: usize,
) -> (Vec<Item>, usize) {
    find_branch_specs_with_mask(root, branch, known, max_files, true)
}

pub(super) fn find_branch_specs_with_mask(
    root: &Path,
    branch: &str,
    known: &[String],
    max_files: usize,
    mask_secrets: bool,
) -> (Vec<Item>, usize) {
    let lower = branch.to_lowercase();
    if GENERIC_BRANCHES.contains(&lower.as_str()) {
        return (Vec::new(), 0);
    }
    let last = branch.rsplit('/').next().unwrap_or(branch);
    let slugs: Vec<&str> = if last == branch {
        vec![branch]
    } else {
        vec![branch, last]
    };
    let mut items = Vec::new();
    let mut masked = 0usize;
    let mut seen = HashSet::new();
    for slug in slugs {
        for file in SPEC_FILE_PRIORITY {
            for prefix in ["specs", "openspec/changes", ".openspec/changes"] {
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
