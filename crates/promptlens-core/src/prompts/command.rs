//! Comando inicial (`/skill`, `$skill`, `@agente`) do prompt e limpeza da saída do modelo.

use regex::Regex;
use std::sync::LazyLock;

static LEAD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^([/$@][A-Za-z][A-Za-z0-9._:-]{0,63})(?:\s+([\s\S]*))?$").unwrap()
});
static BARE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[/$][A-Za-z][A-Za-z0-9._:-]{0,63}$").unwrap());
static SKILL_NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[a-z][a-z0-9-]*$").unwrap());
static TOOL_NAMESPACED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:speckit|openspec|bmad|ecc|impeccable)[._:-][a-z][a-z0-9._:-]*$").unwrap()
});
static COLON_NAMESPACED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^[A-Za-z][A-Za-z0-9_-]*:[A-Za-z][A-Za-z0-9._:-]*$").unwrap());
static FILE_EXT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\.(?:ts|tsx|js|jsx|mjs|cjs|py|go|rs|java|kt|rb|php|cs|vue|svelte|css|scss|html|md|mdx|json|ya?ml|toml|sql|sh|ps1|txt|env|lock)$")
        .unwrap()
});
static PREAMBLE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(here(?:'s| is)[^\n]*?(?:prompt|version)[^\n]*:)\s*\n").unwrap()
});
static FENCE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^```[\w-]*\n([\s\S]*?)\n```$").unwrap());
static THINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<think>[\s\S]*?</think>").unwrap());

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeadCommand {
    pub command: String,
    /// O que vem depois do comando (`""` se o prompt é só o comando).
    pub rest: String,
}

/// `normalizeCmd`: sem o prefixo e com `- _ :` iguais a `.`, em minúsculas.
fn normalize_cmd(cmd: &str) -> String {
    let body = cmd.strip_prefix(['/', '$', '@']).unwrap_or(cmd);
    body.chars()
        .map(|c| {
            if matches!(c, '-' | '_' | ':') {
                '.'
            } else {
                c.to_ascii_lowercase()
            }
        })
        .collect()
}

fn is_known(command: &str, known: &[String]) -> bool {
    let prefix = command.chars().next().unwrap_or('/');
    let lower = command.to_lowercase();
    let normalized = normalize_cmd(command);
    let name = &command[1..];
    known.iter().any(|trigger| {
        if trigger.to_lowercase() == lower {
            return true;
        }
        let t_prefix = trigger.chars().next().unwrap_or('/');
        if prefix == '@' {
            if t_prefix != '@' {
                return false;
            }
        } else if t_prefix == '@' {
            return false;
        }
        if prefix == '$' && t_prefix != '$' && !SKILL_NAME.is_match(name) {
            return false;
        }
        normalize_cmd(trigger) == normalized
    })
}

/// `splitLeadCommand`. `list_read` = a lista de comandos/skills do projeto foi lida de fato;
/// nesse caso só comandos conhecidos valem. Sem lista, `/` aceita nomes de ferramentas
/// conhecidas (`speckit.*`...) ou `ns:nome`, desde que não pareçam arquivos.
pub fn split_lead_command(
    prompt: &str,
    known_triggers: &[String],
    list_read: bool,
) -> Option<LeadCommand> {
    let trimmed = prompt.trim();
    let caps = LEAD.captures(trimmed)?;
    let command = caps.get(1)?.as_str();
    let rest = caps.get(2).map_or("", |m| m.as_str()).to_string();
    let lead = LeadCommand {
        command: command.to_string(),
        rest,
    };
    if is_known(command, known_triggers) {
        return Some(lead);
    }
    if list_read || !command.starts_with('/') {
        return None;
    }
    let name = &command[1..];
    ((TOOL_NAMESPACED.is_match(name) || COLON_NAMESPACED.is_match(name))
        && !FILE_EXT.is_match(name))
    .then_some(lead)
}

/// O prompt é só o comando (nada para melhorar).
pub fn is_bare_command(prompt: &str, known_triggers: &[String]) -> bool {
    let trimmed = prompt.trim();
    BARE.is_match(trimmed)
        || split_lead_command(trimmed, known_triggers, false).is_some_and(|l| l.rest.is_empty())
}

/// `restoreLeadCommand`: devolve o comando na frente, sem duplicar se o modelo o repetiu.
pub fn restore_lead_command(command: &str, enhanced: &str) -> String {
    let text = enhanced.trim();
    let stripped = match text.get(..command.len()) {
        Some(head) if head.eq_ignore_ascii_case(command) => {
            let tail = &text[command.len()..];
            if tail.is_empty() || tail.starts_with(char::is_whitespace) {
                tail.trim()
            } else {
                text
            }
        }
        _ => text,
    };
    if stripped.is_empty() {
        command.to_string()
    } else {
        format!("{command} {stripped}")
    }
}

/// Remove `<think>…</think>` e aparas.
pub fn strip_think(text: &str) -> String {
    THINK.replace_all(text, "").trim().to_string()
}

fn unwrap_tags(text: &str) -> &str {
    for tag in ["request", "prompt", "final_prompt"] {
        let (open, close) = (format!("<{tag}>"), format!("</{tag}>"));
        if let Some(inner) = text
            .strip_prefix(&open)
            .and_then(|t| t.strip_suffix(&close))
        {
            return inner.trim();
        }
    }
    text
}

/// `cleanOutput`: tira o "Here's the prompt:", a cerca de código externa e as tags externas.
pub fn clean_output(text: &str) -> String {
    let mut t = text.trim().to_string();
    t = PREAMBLE.replace(&t, "").to_string();
    if let Some(c) = FENCE.captures(&t) {
        t = c[1].to_string();
    }
    unwrap_tags(t.trim()).trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    fn lead(c: &str, r: &str) -> Option<LeadCommand> {
        Some(LeadCommand {
            command: c.into(),
            rest: r.into(),
        })
    }

    #[test]
    fn lead_command_fixture_cases() {
        assert_eq!(
            split_lead_command("/speckit.specify add dark mode", &[], false),
            lead("/speckit.specify", "add dark mode")
        );
        assert_eq!(
            split_lead_command("/frontend:polish the header", &[], false),
            lead("/frontend:polish", "the header")
        );
        assert_eq!(
            split_lead_command("/tdd fix login timeout", &known(&["/tdd"]), true),
            lead("/tdd", "fix login timeout")
        );
        assert_eq!(
            split_lead_command("$tdd fix the login", &known(&["/tdd"]), true),
            lead("$tdd", "fix the login")
        );
        assert_eq!(
            split_lead_command(
                "$HOME is not expanded in the deploy script",
                &known(&["/home"]),
                true
            ),
            None
        );
        assert_eq!(
            split_lead_command(
                "/tasks returns 500 when the list is empty",
                &known(&["/tdd"]),
                true
            ),
            None
        );
        assert_eq!(
            split_lead_command("/api/v1/users returns 500", &[], false),
            None
        );
        assert_eq!(
            split_lead_command("/app.ts throws an error", &[], false),
            None
        );
        assert_eq!(
            split_lead_command(
                "@alice please check this",
                &known(&["@security-reviewer"]),
                true
            ),
            None
        );
    }

    #[test]
    fn at_triggers_only_match_at_triggers() {
        let k = known(&["@security-reviewer", "/deploy"]);
        assert_eq!(
            split_lead_command("@security-reviewer look", &k, true),
            lead("@security-reviewer", "look")
        );
        assert_eq!(
            split_lead_command("@Security_Reviewer look", &k, true),
            lead("@Security_Reviewer", "look")
        );
        assert_eq!(split_lead_command("@deploy now", &k, true), None);
        assert_eq!(split_lead_command("/security-reviewer now", &k, true), None);
    }

    #[test]
    fn normalized_match_ignores_separators_and_case() {
        let k = known(&["/frontend:polish"]);
        assert_eq!(
            split_lead_command("/frontend-polish x", &k, true),
            lead("/frontend-polish", "x")
        );
        assert_eq!(
            split_lead_command("/Frontend_Polish x", &k, true),
            lead("/Frontend_Polish", "x")
        );
    }

    #[test]
    fn bare_command_detection() {
        assert!(is_bare_command("/speckit.implement", &[]));
        assert!(is_bare_command("  $tdd ", &[]));
        assert!(!is_bare_command("/tdd fix it", &known(&["/tdd"])));
        assert!(!is_bare_command("fix the login", &[]));
        assert!(is_bare_command("@reviewer", &known(&["@reviewer"])));
    }

    #[test]
    fn restore_command_fixture_cases() {
        assert_eq!(
            restore_lead_command("/tdd", "Fix login timeout."),
            "/tdd Fix login timeout."
        );
        assert_eq!(
            restore_lead_command("/tdd", "/tdd Fix login timeout."),
            "/tdd Fix login timeout."
        );
        assert_eq!(restore_lead_command("/speckit.plan", ""), "/speckit.plan");
        assert_eq!(restore_lead_command("/tdd", "/TDD\nFix it"), "/tdd Fix it");
        // só duplica de verdade quando o comando termina ali
        assert_eq!(
            restore_lead_command("/tdd", "/tddx rest"),
            "/tdd /tddx rest"
        );
    }

    #[test]
    fn clean_output_fixture_cases() {
        assert_eq!(clean_output("```markdown\nDo X.\n```"), "Do X.");
        assert_eq!(clean_output("Here's the improved prompt:\nDo Y."), "Do Y.");
        assert_eq!(
            clean_output("<final_prompt>\nDo Z.\n</final_prompt>"),
            "Do Z."
        );
        assert_eq!(clean_output("  Plain text  "), "Plain text");
        assert_eq!(
            clean_output("Here is the final version of your prompt:\n\n```\nA\n```"),
            "A"
        );
    }

    #[test]
    fn strip_think_removes_reasoning() {
        assert_eq!(strip_think("<think>hmm\nmore</think>\nAnswer"), "Answer");
    }
}
