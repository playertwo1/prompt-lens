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
const BUILT_IN_SWARM_COMMANDS: &[&str] = &["/swarm", "/boost", "/teamwork"];

/// Reconhece comandos multiagente embutidos (`/swarm`, `/boost`, `/teamwork`), sem depender de caixa.
pub fn is_built_in_swarm_command(command: &str) -> bool {
    let lower = command.trim().to_ascii_lowercase();
    BUILT_IN_SWARM_COMMANDS.contains(&lower.as_str())
}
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
pub fn normalize_cmd(cmd: &str) -> String {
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

/// Valida se o nome após `$` é identificador de skill (rejeita variáveis como `$HOME`).
pub fn is_skill_identifier(name: &str) -> bool {
    SKILL_NAME.is_match(name)
}

/// Indica se dois gatilhos pertencem ao mesmo escopo de prefixo:
/// `@` só casa com `@`; `$` só cruza com `/` quando `is_skill_identifier` é verdadeiro.
pub fn triggers_compatible(query: &str, candidate: &str) -> bool {
    let prefix = query.chars().next().unwrap_or('/');
    let t_prefix = candidate.chars().next().unwrap_or('/');
    if prefix == '@' {
        if t_prefix != '@' {
            return false;
        }
    } else if t_prefix == '@' {
        return false;
    }
    if prefix == '$' && t_prefix != '$' {
        let name = query.strip_prefix('$').unwrap_or(query);
        if !is_skill_identifier(name) {
            return false;
        }
    }
    true
}

/// Resultado da resolução unificada de um gatilho contra a lista conhecida.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TriggerMatch<'a> {
    None,
    Unique(&'a str),
    /// Múltiplas origens/aliases concorrentes empatam sem desempate silencioso.
    Collision(Vec<&'a str>),
}

/// Colisão de comando reportada durante a montagem ou coleta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandCollision {
    pub command: String,
    pub candidates: Vec<String>,
}

/// Resolve um comando contra `known`:
/// 1. Primeiro tenta grafia exata (case-insensitive, mesmo prefixo).
/// 2. Se não houver match exato, tenta alias normalizado (`- _ :` ↔ `.`) no mesmo escopo.
///
/// Em qualquer etapa, mais de um candidato retorna `TriggerMatch::Collision` sem desempate silencioso.
pub fn resolve_trigger<'a>(command: &str, known: &'a [String]) -> TriggerMatch<'a> {
    let lower = command.to_lowercase();
    let exact: Vec<&'a str> = known
        .iter()
        .filter(|t| t.to_lowercase() == lower)
        .map(String::as_str)
        .collect();
    if exact.len() == 1 {
        return TriggerMatch::Unique(exact[0]);
    }
    if exact.len() > 1 {
        return TriggerMatch::Collision(exact);
    }

    let normalized = normalize_cmd(command);
    let aliases: Vec<&'a str> = known
        .iter()
        .filter(|t| triggers_compatible(command, t) && normalize_cmd(t) == normalized)
        .map(String::as_str)
        .collect();
    match aliases.len() {
        0 => TriggerMatch::None,
        1 => TriggerMatch::Unique(aliases[0]),
        _ => TriggerMatch::Collision(aliases),
    }
}

/// Se o primeiro token de `prompt` colide com múltiplos gatilhos conhecidos, retorna a colisão.
pub fn find_command_collision(prompt: &str, known_triggers: &[String]) -> Option<CommandCollision> {
    let trimmed = prompt.trim();
    let caps = LEAD.captures(trimmed)?;
    let command = caps.get(1)?.as_str();
    if is_built_in_swarm_command(command) {
        return None;
    }
    match resolve_trigger(command, known_triggers) {
        TriggerMatch::Collision(candidates) => Some(CommandCollision {
            command: command.to_string(),
            candidates: candidates.into_iter().map(str::to_string).collect(),
        }),
        TriggerMatch::None | TriggerMatch::Unique(_) => None,
    }
}

/// Troca explicitamente o prefixo de enxame (`/swarm`, `/boost`, `/teamwork`) preservando
/// argumentos, aspas, espaços e ordem do restante do texto.
pub fn replace_swarm_prefix(text: &str, new_swarm_command: &str) -> String {
    let trimmed = text.trim();
    if !is_built_in_swarm_command(new_swarm_command) {
        return trimmed.to_string();
    }
    if let Some(caps) = LEAD.captures(trimmed)
        && let Some(cmd_match) = caps.get(1)
        && is_built_in_swarm_command(cmd_match.as_str())
    {
        let rest = caps.get(2).map_or("", |m| m.as_str());
        return if rest.is_empty() {
            new_swarm_command.trim().to_string()
        } else {
            format!("{} {rest}", new_swarm_command.trim())
        };
    }
    trimmed.to_string()
}

/// `splitLeadCommand`. `list_read` = a lista de comandos/skills do projeto foi lida de fato;
/// nesse caso só comandos conhecidos valem. Sem lista, `/` aceita nomes de ferramentas
/// conhecidas (`speckit.*`...) ou `ns:nome`, desde que não pareçam arquivos.
/// Em caso de colisão entre aliases concorrentes, retorna `None` (sem desempate silencioso).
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
    if is_built_in_swarm_command(command) {
        return Some(lead);
    }
    match resolve_trigger(command, known_triggers) {
        TriggerMatch::Unique(_) => return Some(lead),
        TriggerMatch::Collision(_) => return None,
        TriggerMatch::None => {}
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

/// Indica se `text` (ignorando espaços iniciais) já começa com `command` seguido de fim ou espaço.
pub fn has_lead_command(command: &str, text: &str) -> bool {
    strip_lead_command(command, text).is_some()
}

/// Remove `command` do início de `text` (ignorando espaços iniciais) quando seguido de fim ou espaço,
/// preservando o restante de `text` (incluindo o espaço separador se houver).
pub fn strip_lead_command<'a>(command: &str, text: &'a str) -> Option<&'a str> {
    let trimmed = text.trim_start();
    let head = trimmed.get(..command.len())?;
    if !head.eq_ignore_ascii_case(command) {
        return None;
    }
    let tail = &trimmed[command.len()..];
    if tail.is_empty() || tail.starts_with(char::is_whitespace) {
        Some(tail)
    } else {
        None
    }
}

/// `restoreLeadCommand`: devolve o comando na frente, sem duplicar se o modelo o repetiu.
pub fn restore_lead_command(command: &str, enhanced: &str) -> String {
    let text = enhanced.trim();
    let stripped = match strip_lead_command(command, text) {
        Some(tail) => tail.trim(),
        None => text,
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

/// Limpa um sufixo de continuação: remove `<think>`, preâmbulo, cercas externas e tags externas,
/// preservando espaços/quebras iniciais na fronteira de junção.
pub fn clean_continuation_suffix(raw: &str) -> String {
    let had_leading_think = raw.trim_start().starts_with("<think>");
    let mut t = THINK.replace_all(raw, "").into_owned();
    if had_leading_think {
        if let Some(rest) = t.strip_prefix("\r\n") {
            t = rest.to_string();
        } else if let Some(rest) = t.strip_prefix('\n') {
            t = rest.to_string();
        }
    }
    let trimmed_start = t.trim_start();
    if PREAMBLE.is_match(trimmed_start) {
        t = PREAMBLE.replace(trimmed_start, "").into_owned();
    }
    let trimmed = t.trim();
    if let Some(c) = FENCE.captures(trimmed) {
        t = c[1].to_string();
    }
    let trimmed = t.trim();
    let unwrapped = unwrap_tags(trimmed);
    if unwrapped.len() != trimmed.len() {
        t = unwrapped.to_string();
    }
    t.trim_end().to_string()
}

fn is_overlap_boundary_start(prefix: &str, pos: usize) -> bool {
    if pos == 0 {
        return true;
    }
    let before = prefix[..pos].chars().next_back();
    let at = prefix[pos..].chars().next();
    matches!(before, Some(c) if c.is_whitespace()) || matches!(at, Some(c) if c.is_whitespace())
}

fn is_valid_overlap(overlap: &str, suffix_rest: &str) -> bool {
    let trimmed = overlap.trim();
    if trimmed.is_empty() {
        return false;
    }
    if trimmed.chars().any(char::is_whitespace) {
        return true;
    }
    let char_len = trimmed.chars().count();
    let rest_starts_boundary = suffix_rest.is_empty()
        || suffix_rest
            .chars()
            .next()
            .is_some_and(|c| c.is_whitespace() || c.is_ascii_punctuation());
    (char_len >= 3 && rest_starts_boundary) || char_len >= 5
}

fn find_overlap_len(prefix: &str, suffix: &str) -> usize {
    if prefix.is_empty() || suffix.is_empty() {
        return 0;
    }
    let min_start = prefix.len().saturating_sub(suffix.len());
    let mut start = min_start;
    while start < prefix.len() && !prefix.is_char_boundary(start) {
        start += 1;
    }
    for (rel_idx, _) in prefix[start..].char_indices() {
        let pos = start + rel_idx;
        if !is_overlap_boundary_start(prefix, pos) {
            continue;
        }
        let candidate = &prefix[pos..];
        if let Some(rest) = suffix.strip_prefix(candidate)
            && is_valid_overlap(candidate, rest)
        {
            return candidate.len();
        }
    }
    0
}

/// Costura `suffix` sobre `prefix`, removendo qualquer prefixo sobreposto no início de `suffix`
/// que duplique a cauda de `prefix`.
pub fn stitch_continuation(prefix: &str, suffix: &str) -> String {
    if prefix.is_empty() {
        return suffix.to_string();
    }
    if suffix.is_empty() {
        return prefix.to_string();
    }
    let overlap = find_overlap_len(prefix, suffix);
    if overlap > 0 {
        let mut out = String::with_capacity(prefix.len() + suffix.len() - overlap);
        out.push_str(prefix);
        out.push_str(&suffix[overlap..]);
        return out;
    }
    let trimmed_prefix = prefix.trim_end();
    let trimmed_suffix = suffix.trim_start();
    if trimmed_prefix.len() < prefix.len() || trimmed_suffix.len() < suffix.len() {
        let overlap = find_overlap_len(trimmed_prefix, trimmed_suffix);
        if overlap > 0 {
            let rest = &trimmed_suffix[overlap..];
            let mut out = String::with_capacity(trimmed_prefix.len() + rest.len());
            out.push_str(trimmed_prefix);
            out.push_str(rest);
            return out;
        }
    }
    let mut out = String::with_capacity(prefix.len() + suffix.len());
    out.push_str(prefix);
    out.push_str(suffix);
    out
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
            split_lead_command("/swarm split auth and tests", &[], true),
            lead("/swarm", "split auth and tests")
        );
        assert_eq!(
            split_lead_command("/boost solve deadlock", &[], false),
            lead("/boost", "solve deadlock")
        );
        assert_eq!(
            split_lead_command("/teamwork deliver milestones", &[], true),
            lead("/teamwork", "deliver milestones")
        );
        assert_eq!(
            split_lead_command("/SWARM parallel fix", &[], true),
            lead("/SWARM", "parallel fix")
        );
        assert_eq!(split_lead_command("/unknown something", &[], true), None);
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

    #[test]
    fn stitch_continuation_deduplicates_overlapping_boundaries() {
        // Full prefix repeated.
        assert_eq!(
            stitch_continuation(
                "## Goal\nFix login timeout",
                "## Goal\nFix login timeout\n\n## Steps\n1. Add test"
            ),
            "## Goal\nFix login timeout\n\n## Steps\n1. Add test"
        );
        // Overlapping tail phrase.
        assert_eq!(
            stitch_continuation(
                "Fix login timeout when token expires",
                "when token expires and retry once."
            ),
            "Fix login timeout when token expires and retry once."
        );
        // Overlapping tail word.
        assert_eq!(
            stitch_continuation("Implement the authentication", "authentication flow."),
            "Implement the authentication flow."
        );
        // Trailing space on prefix with repeated tail word.
        assert_eq!(
            stitch_continuation("Implement the authentication ", "authentication flow."),
            "Implement the authentication flow."
        );
        // Mid-word continuation without overlap.
        assert_eq!(
            stitch_continuation("Implement authenti", "cation flow."),
            "Implement authentication flow."
        );
        // Mid-word overlap where model restarts the truncated word.
        assert_eq!(
            stitch_continuation("Implement authen", "authentication flow."),
            "Implement authentication flow."
        );
        // Single-char accidental collision is NOT stripped.
        assert_eq!(
            stitch_continuation("Return a list of items", " such as users."),
            "Return a list of items such as users."
        );
        assert_eq!(
            stitch_continuation("Use the API", "Implementation details"),
            "Use the APIImplementation details"
        );
        // Preserves leading block newlines without overlap.
        assert_eq!(
            stitch_continuation("## Goal\nFix bug", "\n\n## Done when\n- Tests pass"),
            "## Goal\nFix bug\n\n## Done when\n- Tests pass"
        );
    }

    #[test]
    fn clean_continuation_suffix_preserves_leading_boundary_whitespace() {
        assert_eq!(
            clean_continuation_suffix(" flow and tests.\n"),
            " flow and tests."
        );
        assert_eq!(
            clean_continuation_suffix("\n\n## Verification\n- cargo test  "),
            "\n\n## Verification\n- cargo test"
        );
        assert_eq!(
            clean_continuation_suffix("<think>plan</think>\n and add retry."),
            " and add retry."
        );
        assert_eq!(
            clean_continuation_suffix("```markdown\n and add retry.\n```"),
            " and add retry."
        );
    }

    #[test]
    fn c2_resolve_trigger_collision_and_exact_precedence() {
        // Unique alias resolves.
        let single = known(&["/frontend:polish"]);
        assert_eq!(
            resolve_trigger("/frontend-polish", &single),
            TriggerMatch::Unique("/frontend:polish")
        );

        // Two competing aliases return Collision with no silent tie-break.
        let competing = known(&["/frontend:polish", "/frontend_polish"]);
        assert_eq!(
            resolve_trigger("/frontend-polish", &competing),
            TriggerMatch::Collision(vec!["/frontend:polish", "/frontend_polish"])
        );
        assert_eq!(
            split_lead_command("/frontend-polish x", &competing, true),
            None
        );
        assert_eq!(
            find_command_collision("/frontend-polish x", &competing),
            Some(CommandCollision {
                command: "/frontend-polish".into(),
                candidates: known(&["/frontend:polish", "/frontend_polish"]),
            })
        );

        // Exact match takes precedence over normalized alias.
        let with_exact = known(&["/frontend:polish", "/frontend-polish"]);
        assert_eq!(
            resolve_trigger("/frontend-polish", &with_exact),
            TriggerMatch::Unique("/frontend-polish")
        );
        assert_eq!(
            split_lead_command("/frontend-polish x", &with_exact, true),
            lead("/frontend-polish", "x")
        );
    }

    #[test]
    fn c2_preserves_quoted_args_and_explicit_swarm_prefix_switch() {
        let k = known(&["/relatorio"]);
        assert_eq!(
            split_lead_command("/relatorio \"Q4 final.csv\" json", &k, true),
            lead("/relatorio", "\"Q4 final.csv\" json")
        );
        assert_eq!(
            restore_lead_command("/relatorio", "\"Q4 final.csv\" json"),
            "/relatorio \"Q4 final.csv\" json"
        );
        assert_eq!(
            replace_swarm_prefix("/swarm processar \"Q4 final.csv\" json", "/boost"),
            "/boost processar \"Q4 final.csv\" json"
        );
        assert_eq!(
            replace_swarm_prefix("/boost \"Q4 final.csv\" json", "/teamwork"),
            "/teamwork \"Q4 final.csv\" json"
        );
    }
}
