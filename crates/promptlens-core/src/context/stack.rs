//! Detecção de stack (port de `src/context/stack.ts`).
//!
//! Só lê manifestos da raiz e mascara cada linha antes de truncar.

use super::files::read_text;
use super::secrets::redact_secrets_counted;
use fancy_regex::Regex;
use std::path::Path;
use std::sync::LazyLock;

static MAKE_TARGET: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?m)^([A-Za-z0-9_.-]+):(?!=)").unwrap());

fn clip(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// Linhas de uma seção TOML (`[nome]`), sem comentários nem vazias.
fn toml_section<'a>(text: &'a str, name: &str) -> Vec<&'a str> {
    let header = format!("[{name}]");
    let mut inside = false;
    let mut out = Vec::new();
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            inside = t == header;
            continue;
        }
        if inside && !t.is_empty() && !t.starts_with('#') {
            out.push(t);
        }
    }
    out
}

pub struct Stack {
    pub text: Option<String>,
    pub masked: usize,
}

/// `known` = arquivos conhecidos do projeto; `mcp` = nomes de servidores MCP.
pub fn detect_stack(root: &Path, known: &[String], mcp: &[String]) -> Stack {
    let mut masked = 0usize;
    let mut lines: Vec<String> = Vec::new();
    let root_files: Vec<&String> = known.iter().filter(|f| !f.contains('/')).collect();
    let has = |name: &str| root_files.iter().any(|f| f.as_str() == name);
    let mut mask = |s: &str| -> String {
        let (t, n) = redact_secrets_counted(s);
        masked += n;
        t
    };

    if has("package.json") {
        if let Some(text) = read_text(root, "package.json", 300_000) {
            if let Ok(pkg) = serde_json::from_str::<serde_json::Value>(&text) {
                let manager = pkg
                    .get("packageManager")
                    .and_then(|v| v.as_str())
                    .map(|s| s.split('@').next().unwrap_or(s).to_string())
                    .unwrap_or_else(|| {
                        if has("pnpm-lock.yaml") {
                            "pnpm"
                        } else if has("yarn.lock") {
                            "yarn"
                        } else if has("bun.lockb") || has("bun.lock") {
                            "bun"
                        } else {
                            "npm"
                        }
                        .to_string()
                    });
                let name = pkg.get("name").and_then(|v| v.as_str()).unwrap_or("");
                let mono = if pkg.get("workspaces").is_some() {
                    " (monorepo workspaces)"
                } else {
                    ""
                };
                lines.push(format!("Node.js project {name} [{manager}]{mono}").replace("  ", " "));
                let mut deps: Vec<&String> = Vec::new();
                for key in ["dependencies", "devDependencies"] {
                    if let Some(obj) = pkg.get(key).and_then(|v| v.as_object()) {
                        deps.extend(obj.keys());
                    }
                }
                if !deps.is_empty() {
                    let list: Vec<&str> = deps.iter().take(30).map(|s| s.as_str()).collect();
                    lines.push(format!("Dependencies: {}", list.join(", ")));
                }
                if let Some(scripts) = pkg.get("scripts").and_then(|v| v.as_object()) {
                    let mut rows = Vec::new();
                    for (k, v) in scripts.iter().take(25) {
                        let value = mask(v.as_str().unwrap_or(""));
                        rows.push(format!("  {k}: {}", clip(&value, 120)));
                    }
                    if !rows.is_empty() {
                        lines.push(format!("Scripts:\n{}", rows.join("\n")));
                    }
                }
            }
        }
    }
    if has("tsconfig.json") {
        lines.push("TypeScript (tsconfig.json)".to_string());
    }
    if has("deno.json") || has("deno.jsonc") {
        lines.push("Deno project".to_string());
    }
    if has("pyproject.toml") {
        if let Some(text) = read_text(root, "pyproject.toml", 300_000) {
            let tool = if has("uv.lock") {
                " (uv)"
            } else if has("poetry.lock") {
                " (poetry)"
            } else {
                ""
            };
            lines.push(format!("Python project{tool} (pyproject.toml)"));
            for section in [
                "project",
                "tool.poetry",
                "tool.pytest.ini_options",
                "project.scripts",
            ] {
                let body: Vec<String> = toml_section(&text, section)
                    .into_iter()
                    .take(15)
                    .map(|l| mask(l))
                    .collect();
                if !body.is_empty() {
                    lines.push(format!("[{section}]\n{}", body.join("\n")));
                }
            }
        }
    } else if has("requirements.txt") {
        if let Some(text) = read_text(root, "requirements.txt", 300_000) {
            let names: Vec<String> = text
                .lines()
                .map(|l| mask(l.trim()))
                .filter(|l| !l.is_empty() && !l.starts_with('#'))
                .map(|l| {
                    l.split(['=', '<', '>', '~', '!', ';', '[', ' '])
                        .next()
                        .unwrap_or("")
                        .to_string()
                })
                .filter(|l| !l.is_empty())
                .take(25)
                .collect();
            lines.push(format!(
                "Python project (requirements.txt): {}",
                names.join(", ")
            ));
        }
    }
    if has("go.mod") {
        if let Some(text) = read_text(root, "go.mod", 300_000) {
            let head: Vec<String> = text.lines().take(3).map(|l| mask(l)).collect();
            lines.push(format!("Go: {} (test: go test ./...)", head.join(" | ")));
        }
    }
    if has("Cargo.toml") {
        if let Some(text) = read_text(root, "Cargo.toml", 300_000) {
            lines.push("Rust (cargo build / cargo test)".to_string());
            for (section, max) in [("package", 6), ("dependencies", 20)] {
                let body: Vec<String> = toml_section(&text, section)
                    .into_iter()
                    .take(max)
                    .map(|l| mask(l))
                    .collect();
                if !body.is_empty() {
                    lines.push(format!("[{section}]\n{}", body.join("\n")));
                }
            }
        }
    }
    for (file, label) in [
        ("pom.xml", "Java/Maven (mvn test)"),
        ("composer.json", "PHP/Composer"),
        ("Gemfile", "Ruby/Bundler"),
        ("pubspec.yaml", "Dart/Flutter (flutter test)"),
    ] {
        if has(file) {
            lines.push(label.to_string());
        }
    }
    if has("build.gradle") || has("build.gradle.kts") {
        lines.push("Gradle (./gradlew test)".to_string());
    }
    if root_files
        .iter()
        .any(|f| f.ends_with(".csproj") || f.ends_with(".sln"))
    {
        lines.push(".NET (dotnet build / dotnet test)".to_string());
    }
    if has("Dockerfile") || has("docker-compose.yml") || has("compose.yaml") {
        lines.push("Docker present".to_string());
    }
    for file in ["Makefile", "justfile", "Justfile"] {
        if !has(file) {
            continue;
        }
        if let Some(text) = read_text(root, file, 300_000) {
            let targets: Vec<String> = MAKE_TARGET
                .captures_iter(&text)
                .flatten()
                .filter_map(|c| c.get(1).map(|m| m.as_str().to_string()))
                .filter(|t| !t.starts_with('.'))
                .take(25)
                .collect();
            if !targets.is_empty() {
                lines.push(format!("{file} targets: {}", targets.join(", ")));
            }
        }
        break;
    }
    let workflows: Vec<&str> = known
        .iter()
        .filter(|f| f.starts_with(".github/workflows/"))
        .map(|f| f.rsplit('/').next().unwrap_or(f))
        .take(5)
        .collect();
    if !workflows.is_empty() {
        lines.push(format!("CI workflows: {}", workflows.join(", ")));
    }
    if !mcp.is_empty() {
        lines.push(format!("MCP servers configured: {}", mcp.join(", ")));
    }
    Stack {
        text: (!lines.is_empty()).then(|| lines.join("\n")),
        masked,
    }
}
