//! Instruções do repositório (port de `src/context/instructions.ts`):
//! `AGENTS.md`, `CLAUDE.md`, `.cursorrules`, specs, regras modulares e README.

use super::Item;
use super::cancel::{CancellationToken, Cancelled};
use super::files::{basename, read_text};
use super::secrets::{RedactionEntry, redact_file_with_entries};
use fancy_regex::Regex;
use std::path::Path;
use std::sync::LazyLock;

pub const RULE_FILES: &[&str] = &[
    "AGENTS.md",
    "CLAUDE.md",
    ".claude/CLAUDE.md",
    "GEMINI.md",
    ".github/copilot-instructions.md",
    ".cursorrules",
    ".windsurfrules",
    ".clinerules",
    "CONTRIBUTING.md",
];
pub const SPEC_RULE_FILES: &[&str] = &[
    ".specify/memory/constitution.md",
    "openspec/config.yaml",
    "openspec/project.md",
    ".openspec/config.yaml",
    ".openspec/project.md",
];
pub const MAX_MODULAR_READS: usize = 24;
pub const MAX_UNCONDITIONAL_MODULAR: usize = 6;
pub const MAX_RULE_CHARS: usize = 4000;
pub const MAX_MODULAR_CHARS: usize = 1500;
pub const MAX_SCOPED_MATCHES: usize = 4;
pub const CUT: &str = "\n…(truncated)";

/// Corta em `max` caracteres acrescentando o marcador de truncamento.
pub fn cap(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let head: String = text.chars().take(max).collect();
    format!("{head}{CUT}")
}

fn re_i(p: &str) -> Regex {
    Regex::new(&format!("(?i){p}")).unwrap_or_else(|e| panic!("regex inválida `{p}`: {e}"))
}

static MODULAR: LazyLock<Regex> = LazyLock::new(|| {
    re_i(
        r"^(?:\.claude/rules/[^/]+\.md|\.cursor/rules/[^/]+\.mdc?|\.github/instructions/[^/]+\.instructions\.md)$",
    )
});
static README_NAME: LazyLock<Regex> = LazyLock::new(|| re_i(r"^readme(\.md|\.rst|\.txt)?$"));
static HEADING: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(#{1,4})\s+(.*)$").unwrap());
static WANTED_HEADING: LazyLock<Regex> = LazyLock::new(|| {
    re_i(
        r"install|setup|getting started|usage|develop|test|build|run|contribut|architecture|structure|overview|stack|scripts|commands",
    )
});
static HTML_TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]+>").unwrap());
static MD_IMAGE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"!\[[^\]]*\]\([^)]*\)").unwrap());

pub fn is_modular_rule(file: &str) -> bool {
    MODULAR.is_match(file).unwrap_or(false)
}

#[derive(Debug, Default, Clone)]
pub struct Frontmatter {
    pub always_apply: bool,
    pub globs: Vec<String>,
    pub description: Option<String>,
    pub body: String,
}

fn unquote(s: &str) -> String {
    s.trim().trim_matches(|c| c == '"' || c == '\'').to_string()
}

/// Lê o frontmatter YAML mínimo (`alwaysApply`, `globs`, `paths`, `description`).
pub fn parse_frontmatter(text: &str) -> Frontmatter {
    let text = text.trim_start_matches('\u{feff}');
    let mut fm = Frontmatter {
        body: text.to_string(),
        ..Default::default()
    };
    let Some(rest) = text
        .strip_prefix("---\n")
        .or_else(|| text.strip_prefix("---\r\n"))
    else {
        return fm;
    };
    let Some(end) = rest.find("\n---") else {
        return fm;
    };
    let header = &rest[..end];
    let after = &rest[end + 4..];
    fm.body = after.trim_start_matches(['\r', '\n']).to_string();
    let mut in_list = false;
    for line in header.lines() {
        let trimmed = line.trim();
        if in_list {
            if let Some(item) = trimmed.strip_prefix('-') {
                fm.globs.push(unquote(item));
                continue;
            }
            in_list = false;
        }
        let Some((key, value)) = trimmed.split_once(':') else {
            continue;
        };
        let value = value.trim();
        match key.trim() {
            "alwaysApply" => fm.always_apply = value.eq_ignore_ascii_case("true"),
            "description" if !value.is_empty() => fm.description = Some(unquote(value)),
            "globs" | "paths" => {
                if value.is_empty() {
                    in_list = true;
                } else {
                    let inner = value.trim_start_matches('[').trim_end_matches(']');
                    fm.globs
                        .extend(inner.split(',').map(unquote).filter(|g| !g.is_empty()));
                }
            }
            _ => {}
        }
    }
    fm
}

fn is_unconditional(fm: &Frontmatter) -> bool {
    fm.always_apply
        || fm.globs.is_empty()
        || fm
            .globs
            .iter()
            .any(|g| g == "*" || g == "**" || g == "**/*")
}

fn compile_scoped_globs(globs: &[String]) -> globset::GlobSet {
    let mut builder = globset::GlobSetBuilder::new();
    for g in globs {
        if let Ok(glob) = globset::Glob::new(g) {
            builder.add(glob);
        }
    }
    builder
        .build()
        .unwrap_or_else(|_| globset::GlobSet::empty())
}

#[derive(Debug, Clone)]
pub struct ScopedRule {
    pub path: String,
    pub globs: Vec<String>,
    pub content: String,
    pub secrets_masked: usize,
    pub masked_secrets: Vec<RedactionEntry>,
    matcher: globset::GlobSet,
}

/// Regras com `globs` que casam com algum dos caminhos (máx. 4).
pub fn match_scoped_rules<'a>(scoped: &'a [ScopedRule], paths: &[String]) -> Vec<&'a ScopedRule> {
    let mut out = Vec::new();
    for rule in scoped {
        if !rule.matcher.is_empty() && paths.iter().any(|p| rule.matcher.is_match(p)) {
            out.push(rule);
            if out.len() >= MAX_SCOPED_MATCHES {
                break;
            }
        }
    }
    out
}

/// Resumo do README: introdução + seções cujo título interessa ao agente.
pub fn readme_digest(text: &str, max: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let clean = |s: &str| -> String {
        let s = MD_IMAGE.replace_all(s, "");
        HTML_TAG.replace_all(&s, "").trim().to_string()
    };
    let mut intro: Vec<String> = Vec::new();
    let mut i = 0;
    let mut seen_h1 = false;
    while i < lines.len() {
        let line = lines[i];
        if let Ok(Some(c)) = HEADING.captures(line) {
            let level = c.get(1).map_or(0, |m| m.as_str().len());
            if level == 1 && !seen_h1 {
                seen_h1 = true;
                i += 1;
                continue;
            }
            break;
        }
        let cleaned = clean(line);
        if !cleaned.is_empty() {
            intro.push(cleaned);
        }
        i += 1;
    }
    let mut out = cap_plain(&intro.join("\n"), max / 4);
    let mut keep = false;
    while i < lines.len() {
        let line = lines[i];
        if let Ok(Some(c)) = HEADING.captures(line) {
            let title = c.get(2).map_or("", |m| m.as_str());
            keep = WANTED_HEADING.is_match(title).unwrap_or(false);
            if keep {
                out.push_str(&format!("\n\n{line}"));
            }
        } else if keep {
            let cleaned = clean(line);
            if !cleaned.is_empty() {
                out.push('\n');
                out.push_str(&cleaned);
            }
        }
        i += 1;
    }
    cap_plain(out.trim(), max)
}

fn cap_plain(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        let head: String = text.chars().take(max).collect();
        format!("{head}…")
    }
}

#[derive(Default)]
pub struct Rules {
    /// Arquivos "Always include" (`kind = file`).
    pub extras: Vec<Item>,
    /// Regras primárias e modulares incondicionais (`kind = rules`).
    pub rules: Vec<Item>,
    /// Constituição/specs do projeto (`kind = spec`).
    pub specs: Vec<Item>,
    pub scoped: Vec<ScopedRule>,
    pub readme: Option<Item>,
    pub masked: usize,
}

fn read_masked(
    root: &Path,
    rel: &str,
    max_bytes: usize,
    mask_secrets: bool,
    masked: &mut usize,
) -> Option<(String, usize, Vec<RedactionEntry>)> {
    let raw = read_text(root, rel, max_bytes)?;
    if mask_secrets {
        let report = redact_file_with_entries(rel, &raw);
        *masked += report.count;
        Some((report.text, report.count, report.entries))
    } else {
        Some((raw, 0, Vec::new()))
    }
}

/// Lê regras, specs, arquivos "Always include" e o README dentro de `budget`.
/// Mascara SEMPRE antes de truncar (quando `mask_secrets` está ativo).
pub fn read_project_rules(
    root: &Path,
    known: &[String],
    extra_files: &[String],
    budget: usize,
    cancel: &CancellationToken,
) -> Result<Rules, Cancelled> {
    read_project_rules_with_mask(root, known, extra_files, budget, true, cancel)
}

fn normalize_extra_pattern(raw: &str) -> Option<String> {
    let mut s = raw.trim().replace('\\', "/");
    while let Some(rest) = s.strip_prefix("./") {
        s = rest.to_string();
    }
    while let Some(rest) = s.strip_prefix('/') {
        s = rest.to_string();
    }
    if s.is_empty() { None } else { Some(s) }
}

fn is_glob_pattern(pattern: &str) -> bool {
    pattern.contains(['*', '?', '[', '{'])
}

/// Verifica se uma entrada de `always_include` (caminho exato ou glob) casa com `path`.
pub fn matches_extra_pattern(pattern: &str, path: &str) -> bool {
    let Some(pat) = normalize_extra_pattern(pattern) else {
        return false;
    };
    let Some(norm_path) = normalize_extra_pattern(path) else {
        return false;
    };
    if is_glob_pattern(&pat) {
        globset::GlobBuilder::new(&pat)
            .literal_separator(true)
            .build()
            .is_ok_and(|g| g.compile_matcher().is_match(&norm_path))
    } else {
        pat == norm_path
    }
}

/// Resolve entradas de `always_include`: caminhos relativos exatos e padrões glob
/// contra os arquivos descobertos do repositório (`known`), preservando ordem e sem duplicatas.
pub(super) fn resolve_extra_files(extra_files: &[String], known: &[String]) -> Vec<String> {
    use globset::GlobBuilder;
    let mut resolved = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for raw in extra_files {
        let Some(pat) = normalize_extra_pattern(raw) else {
            continue;
        };
        if is_glob_pattern(&pat) {
            let Ok(glob) = GlobBuilder::new(&pat).literal_separator(true).build() else {
                continue;
            };
            let matcher = glob.compile_matcher();
            for candidate in known {
                if matcher.is_match(candidate) && seen.insert(candidate.clone()) {
                    resolved.push(candidate.clone());
                }
            }
        } else if seen.insert(pat.clone()) {
            resolved.push(pat);
        }
    }
    resolved
}

pub(super) fn read_project_rules_with_mask(
    root: &Path,
    known: &[String],
    extra_files: &[String],
    budget: usize,
    mask_secrets: bool,
    cancel: &CancellationToken,
) -> Result<Rules, Cancelled> {
    let mut out = Rules::default();
    let has = |f: &str| known.iter().any(|k| k == f);
    let mut used = 0usize;

    // "Always include" vem primeiro e dispõe do orçamento inteiro.
    // Cada caminho resolvido passa por `read_masked` -> `files::read_text` (confinado e sem sensíveis).
    for rel in resolve_extra_files(extra_files, known) {
        cancel.check()?;
        if used >= budget {
            break;
        }
        if let Some((text, n, entries)) =
            read_masked(root, &rel, 200_000, mask_secrets, &mut out.masked)
        {
            let content = cap(&text, MAX_RULE_CHARS.min(budget - used));
            used += content.chars().count();
            out.extras.push(
                Item::new(&format!("extra:{rel}"), "file", &rel, content)
                    .with_redactions(n, entries),
            );
        }
    }

    // Reserva: metade do 1/3 para specs e metade para regras modulares; o que
    // um não usa passa para o outro.
    let half = budget / 6;
    let mut spec_used = 0usize;
    for rel in SPEC_RULE_FILES.iter().filter(|f| has(f)) {
        cancel.check()?;
        if spec_used >= half {
            break;
        }
        if let Some((text, n, entries)) =
            read_masked(root, rel, 200_000, mask_secrets, &mut out.masked)
        {
            let content = cap(&text, MAX_RULE_CHARS.min(half - spec_used));
            spec_used += content.chars().count();
            out.specs.push(
                Item::new(&format!("spec:{rel}"), "spec", rel, content)
                    .with_note("project spec")
                    .with_redactions(n, entries),
            );
        }
    }

    let mut modular: Vec<&String> = known.iter().filter(|f| is_modular_rule(f)).collect();
    modular.sort();
    let modular_cap = half + (half - spec_used.min(half));
    let mut modular_used = 0usize;
    let mut unconditional = 0usize;
    for rel in modular.into_iter().take(MAX_MODULAR_READS) {
        cancel.check()?;
        let Some((text, n, entries)) =
            read_masked(root, rel, 200_000, mask_secrets, &mut out.masked)
        else {
            continue;
        };
        let fm = parse_frontmatter(&text);
        if is_unconditional(&fm) {
            if unconditional >= MAX_UNCONDITIONAL_MODULAR || modular_used >= modular_cap {
                continue;
            }
            let content = cap(&fm.body, MAX_MODULAR_CHARS.min(modular_cap - modular_used));
            modular_used += content.chars().count();
            unconditional += 1;
            out.rules.push(
                Item::new(&format!("rules:{rel}"), "rules", rel, content)
                    .with_redactions(n, entries),
            );
        } else {
            let matcher = compile_scoped_globs(&fm.globs);
            out.scoped.push(ScopedRule {
                path: rel.clone(),
                globs: fm.globs,
                content: cap(&fm.body, MAX_MODULAR_CHARS),
                secrets_masked: n,
                masked_secrets: entries,
                matcher,
            });
        }
    }

    used += spec_used + modular_used;
    for rel in RULE_FILES.iter().filter(|f| has(f)) {
        cancel.check()?;
        if used >= budget {
            break;
        }
        if let Some((text, n, entries)) =
            read_masked(root, rel, 200_000, mask_secrets, &mut out.masked)
        {
            let content = cap(&text, MAX_RULE_CHARS.min(budget - used));
            used += content.chars().count();
            out.rules.insert(
                out.rules
                    .iter()
                    .take_while(|i| RULE_FILES.contains(&i.label.as_str()))
                    .count(),
                Item::new(&format!("rules:{rel}"), "rules", rel, content)
                    .with_redactions(n, entries),
            );
        }
    }

    if used < budget {
        let readme = known
            .iter()
            .filter(|f| !f.contains('/'))
            .find(|f| README_NAME.is_match(basename(f)).unwrap_or(false));
        if let Some(rel) = readme
            && let Some((text, n, entries)) =
                read_masked(root, rel, 200_000, mask_secrets, &mut out.masked)
        {
            let digest = readme_digest(&text, 3500.min(budget - used));
            if !digest.is_empty() {
                out.readme = Some(
                    Item::new("readme", "file", rel, digest)
                        .with_note("README digest")
                        .with_redactions(n, entries),
                );
            }
        }
    }
    Ok(out)
}
