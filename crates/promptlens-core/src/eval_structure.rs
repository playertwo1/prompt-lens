//! Avaliador determinístico e 100% offline de estruturas de prompt.
//!
//! Monta os prompts `system` e `user` para casos de teste configuráveis (ou padrões) usando
//! as regras ativas, instruções personalizadas, estilo e agente alvo, e valida termos
//! obrigatórios, padrões regex proibidos, comando inicial, regras ativas, idioma, seções e
//! orçamento de caracteres — sem realizar nenhuma chamada de rede ou invocar provedores.

use crate::context::format::build_user_message;
use crate::prompts::{
    Style, SystemPromptInput, agent_hint, build_system_prompt, detect_language, language_name,
    split_lead_command,
};
use crate::rules::Structure;
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Limite máximo de casos de avaliação persistidos localmente.
pub const MAX_EVAL_CASES: usize = 100;

/// Limite de tamanho compilado (em bytes) para padrões regex fornecidos pelo usuário.
pub const EVAL_REGEX_SIZE_LIMIT: usize = 256 * 1024;

/// Limite de tamanho do autômato DFA (em bytes) para evitar travamentos em regexes complexas.
pub const EVAL_REGEX_DFA_SIZE_LIMIT: usize = 256 * 1024;

fn default_true() -> bool {
    true
}

fn default_language() -> String {
    "auto".to_string()
}

/// Asserções determinísticas aplicadas à saída ao vivo do modelo e metadados de execução.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputAssertions {
    /// Substrings obrigatórias que devem aparecer na saída gerada.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contains: Vec<String>,
    /// Padrões regex proibidos na saída gerada (compilados com limites de memória e DFA).
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        alias = "forbidden_regex"
    )]
    pub forbidden_regex: Vec<String>,
    /// Exige que a saída (após `trim`) seja um documento JSON sintaticamente válido.
    #[serde(default, skip_serializing_if = "is_false", alias = "must_be_json")]
    pub must_be_json: bool,
    /// Títulos de seção obrigatórios na saída (ex.: `## Goal`, `Constraints:`, etc.).
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        alias = "required_sections"
    )]
    pub required_sections: Vec<String>,
    /// Limite máximo de caracteres Unicode na saída gerada.
    #[serde(default, skip_serializing_if = "Option::is_none", alias = "max_chars")]
    pub max_chars: Option<usize>,
    /// Latência máxima permitida (em milissegundos) para a resposta do modelo.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        alias = "max_latency_ms"
    )]
    pub max_latency_ms: Option<u64>,
}

fn is_false(v: &bool) -> bool {
    !*v
}

impl OutputAssertions {
    /// `true` quando nenhuma asserção determinística de saída está configurada.
    pub fn is_empty(&self) -> bool {
        self.contains.is_empty()
            && self.forbidden_regex.is_empty()
            && !self.must_be_json
            && self.required_sections.is_empty()
            && self.max_chars.is_none()
            && self.max_latency_ms.is_none()
    }

    /// Quantidade total de verificações determinísticas configuradas.
    pub fn assertion_count(&self) -> usize {
        self.contains.len()
            + self.forbidden_regex.len()
            + usize::from(self.must_be_json)
            + self.required_sections.len()
            + usize::from(self.max_chars.is_some())
            + usize::from(self.max_latency_ms.is_some())
    }

    /// Normaliza os campos removendo entradas vazias e limites inválidos (`0`).
    pub fn sanitize(self) -> Self {
        Self {
            contains: self
                .contains
                .into_iter()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect(),
            forbidden_regex: self
                .forbidden_regex
                .into_iter()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect(),
            must_be_json: self.must_be_json,
            required_sections: self
                .required_sections
                .into_iter()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect(),
            max_chars: self.max_chars.filter(|&n| n > 0),
            max_latency_ms: self.max_latency_ms.filter(|&n| n > 0),
        }
    }
}

/// Tipo de asserção determinística executada sobre uma resposta ao vivo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AssertionKind {
    Contains,
    ForbiddenRegex,
    ValidJson,
    RequiredSection,
    MaxChars,
    MaxLatencyMs,
}

/// Resultado individual de uma asserção determinística sobre a saída do modelo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssertionCheckResult {
    pub kind: AssertionKind,
    pub target: String,
    pub passed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// Relatório estruturado das asserções determinísticas sobre uma resposta ao vivo.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputAssertionReport {
    pub checks: Vec<AssertionCheckResult>,
    pub output_chars: usize,
    pub latency_ms: u64,
}

impl OutputAssertionReport {
    /// `true` quando todas as asserções configuradas passaram (ou quando não há asserções).
    pub fn passed(&self) -> bool {
        self.checks.iter().all(|c| c.passed)
    }

    pub fn passed_count(&self) -> usize {
        self.checks.iter().filter(|c| c.passed).count()
    }

    pub fn total_count(&self) -> usize {
        self.checks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.checks.is_empty()
    }

    pub fn failure_reasons(&self) -> Vec<&str> {
        self.checks
            .iter()
            .filter(|c| !c.passed)
            .filter_map(|c| c.reason.as_deref())
            .collect()
    }
}

/// Verifica se a saída contém um título de seção obrigatório (ex.: `## Goal`, `**Goal**`, `Goal:`).
fn output_contains_section_heading(output: &str, section: &str) -> bool {
    let target = section.trim().to_lowercase();
    if target.is_empty() {
        return true;
    }
    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        // Strip leading markdown heading hashes (`#`, `##`, etc.)
        let without_hashes = trimmed.trim_start_matches('#').trim();
        // Strip surrounding bold/italic markers (`**Section**`, `__Section__`)
        let cleaned = without_hashes
            .trim_matches('*')
            .trim_matches('_')
            .trim()
            .trim_end_matches(':')
            .trim()
            .to_lowercase();
        if cleaned == target {
            return true;
        }
        // Also match if line starts with `#` heading containing the section name as prefix (e.g. `## Goal (v2)`)
        if trimmed.starts_with('#') && cleaned.starts_with(&target) {
            let rest = &cleaned[target.len()..];
            if rest.is_empty() || !rest.chars().next().unwrap_or(' ').is_alphanumeric() {
                return true;
            }
        }
    }
    false
}

/// Avalia todas as asserções determinísticas configuradas contra a saída ao vivo e a latência.
pub fn evaluate_output_assertions(
    output: &str,
    latency_ms: u64,
    assertions: &OutputAssertions,
) -> OutputAssertionReport {
    let output_chars = output.chars().count();
    let mut checks = Vec::with_capacity(assertions.assertion_count());

    for needle in &assertions.contains {
        let trimmed = needle.trim();
        if trimmed.is_empty() {
            continue;
        }
        let passed = output.contains(trimmed);
        checks.push(AssertionCheckResult {
            kind: AssertionKind::Contains,
            target: trimmed.to_string(),
            passed,
            reason: (!passed).then(|| format!("Missing required text: \"{trimmed}\"")),
        });
    }

    for pattern in &assertions.forbidden_regex {
        let trimmed = pattern.trim();
        if trimmed.is_empty() {
            continue;
        }
        match validate_forbidden_pattern(trimmed) {
            Ok(re) => {
                let matched = re.is_match(output);
                checks.push(AssertionCheckResult {
                    kind: AssertionKind::ForbiddenRegex,
                    target: trimmed.to_string(),
                    passed: !matched,
                    reason: matched.then(|| format!("Matched forbidden regex: /{trimmed}/")),
                });
            }
            Err(err) => {
                checks.push(AssertionCheckResult {
                    kind: AssertionKind::ForbiddenRegex,
                    target: trimmed.to_string(),
                    passed: false,
                    reason: Some(format!("Invalid regex \"{trimmed}\": {err}")),
                });
            }
        }
    }

    if assertions.must_be_json {
        let trimmed = output.trim();
        match serde_json::from_str::<serde_json::Value>(trimmed) {
            Ok(_) => checks.push(AssertionCheckResult {
                kind: AssertionKind::ValidJson,
                target: "json".to_string(),
                passed: true,
                reason: None,
            }),
            Err(err) => checks.push(AssertionCheckResult {
                kind: AssertionKind::ValidJson,
                target: "json".to_string(),
                passed: false,
                reason: Some(format!("Output is not valid JSON: {err}")),
            }),
        }
    }

    for section in &assertions.required_sections {
        let trimmed = section.trim();
        if trimmed.is_empty() {
            continue;
        }
        let passed = output_contains_section_heading(output, trimmed);
        checks.push(AssertionCheckResult {
            kind: AssertionKind::RequiredSection,
            target: trimmed.to_string(),
            passed,
            reason: (!passed).then(|| format!("Missing required section heading: \"{trimmed}\"")),
        });
    }

    if let Some(max) = assertions.max_chars {
        let passed = output_chars <= max;
        checks.push(AssertionCheckResult {
            kind: AssertionKind::MaxChars,
            target: max.to_string(),
            passed,
            reason: (!passed)
                .then(|| format!("Output length {output_chars} exceeds max {max} chars")),
        });
    }

    if let Some(max_ms) = assertions.max_latency_ms {
        let passed = latency_ms <= max_ms;
        checks.push(AssertionCheckResult {
            kind: AssertionKind::MaxLatencyMs,
            target: max_ms.to_string(),
            passed,
            reason: (!passed).then(|| format!("Latency {latency_ms} ms exceeds max {max_ms} ms")),
        });
    }

    OutputAssertionReport {
        checks,
        output_chars,
        latency_ms,
    }
}

/// Caso de avaliação offline e ao vivo de estruturas de prompt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EvalCase {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(alias = "prompt")]
    pub request: String,
    #[serde(default = "default_language", alias = "expectedLanguage")]
    pub language: String,
    #[serde(default, alias = "mustKeep")]
    pub must_keep: Vec<String>,
    #[serde(default, alias = "forbiddenPatterns")]
    pub forbidden_patterns: Vec<String>,
    #[serde(default, alias = "expectedLeadCommand")]
    pub expected_lead_command: Option<String>,
    #[serde(default, alias = "maxChars")]
    pub max_chars: Option<usize>,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(
        default,
        skip_serializing_if = "OutputAssertions::is_empty",
        alias = "output_assertions"
    )]
    pub output_assertions: OutputAssertions,
}

impl EvalCase {
    /// Rótulo curto exibido nos cartões e relatórios (nome se preenchido, senão o próprio pedido).
    pub fn display_label(&self) -> &str {
        let name = self.name.trim();
        if !name.is_empty() {
            name
        } else {
            self.request.trim()
        }
    }
}

/// Contexto ativo aplicado em toda execução de avaliação offline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvalContext {
    pub rules: Vec<String>,
    pub custom_instructions: String,
    pub agent: Option<String>,
    pub style: Style,
    pub output_language: String,
}

impl Default for EvalContext {
    fn default() -> Self {
        Self {
            rules: Vec::new(),
            custom_instructions: String::new(),
            agent: None,
            style: Style::Balanced,
            output_language: "auto".to_string(),
        }
    }
}

/// Casos padrão PT-BR e EN usados quando ainda não há casos salvos ou sem `--cases` na CLI.
pub fn default_eval_cases() -> Vec<EvalCase> {
    vec![
        EvalCase {
            id: "default-pt".into(),
            name: "PT-BR padrão".into(),
            request: "Corrija o erro em src/ação.rs e preserve os dados.".into(),
            language: "pt".into(),
            must_keep: vec!["src/ação.rs".into(), "preserve os dados".into()],
            forbidden_patterns: Vec::new(),
            expected_lead_command: None,
            max_chars: None,
            enabled: true,
            output_assertions: OutputAssertions::default(),
        },
        EvalCase {
            id: "default-en".into(),
            name: "EN default".into(),
            request: "Review auth.ts and do not change the public API.".into(),
            language: "en".into(),
            must_keep: vec!["auth.ts".into(), "do not change the public API".into()],
            forbidden_patterns: Vec::new(),
            expected_lead_command: None,
            max_chars: None,
            enabled: true,
            output_assertions: OutputAssertions::default(),
        },
    ]
}

/// Os oito casos de referência extraídos de `docs/fork-reference/fixtures-eval.json`.
pub fn reference_eval_cases() -> Vec<EvalCase> {
    vec![
        EvalCase {
            id: "eval-concise-rename".into(),
            name: "concise rename".into(),
            request: "rename the History tab to Log everywhere, also in the vi and zh translations"
                .into(),
            language: "en".into(),
            must_keep: vec!["History".into(), "Log".into()],
            forbidden_patterns: Vec::new(),
            expected_lead_command: None,
            max_chars: Some(800),
            enabled: true,
            output_assertions: OutputAssertions::default(),
        },
        EvalCase {
            id: "eval-follow-up-detailed".into(),
            name: "follow-up answer, detailed style".into(),
            request: "ok, dùng cách 2 đi".into(),
            language: "vi".into(),
            must_keep: vec!["2".into()],
            forbidden_patterns: vec!["(?m)^#{1,4} ".into()],
            expected_lead_command: None,
            max_chars: Some(300),
            enabled: true,
            output_assertions: OutputAssertions::default(),
        },
        EvalCase {
            id: "eval-slash-tdd-vietnamese".into(),
            name: "slash command /tdd, Vietnamese".into(),
            request: "/tdd sửa lỗi session hết hạn sớm khi người dùng đổi tab".into(),
            language: "vi".into(),
            must_keep: vec!["session".into()],
            forbidden_patterns: Vec::new(),
            expected_lead_command: Some("/tdd".into()),
            max_chars: None,
            enabled: true,
            output_assertions: OutputAssertions::default(),
        },
        EvalCase {
            id: "eval-speckit-specify-what-why".into(),
            name: "Spec Kit /speckit.specify stays What & Why".into(),
            request: "/speckit.specify cho phép xuất lịch sử prompt ra file JSON để sao lưu".into(),
            language: "vi".into(),
            must_keep: vec!["JSON".into()],
            forbidden_patterns: vec![r"\bsrc/[\w./-]+\.\w+".into()],
            expected_lead_command: Some("/speckit.specify".into()),
            max_chars: None,
            enabled: true,
            output_assertions: OutputAssertions::default(),
        },
        EvalCase {
            id: "eval-bare-command-no-llm".into(),
            name: "bare command stays as it came".into(),
            request: "/speckit.implement".into(),
            language: "auto".into(),
            must_keep: vec!["/speckit.implement".into()],
            forbidden_patterns: Vec::new(),
            expected_lead_command: Some("/speckit.implement".into()),
            max_chars: None,
            enabled: true,
            output_assertions: OutputAssertions::default(),
        },
        EvalCase {
            id: "eval-not-command-dollar-home".into(),
            name: "not a command: $HOME".into(),
            request: "$HOME is not expanded in the deploy script".into(),
            language: "en".into(),
            must_keep: vec!["$HOME".into()],
            forbidden_patterns: Vec::new(),
            expected_lead_command: None,
            max_chars: None,
            enabled: true,
            output_assertions: OutputAssertions::default(),
        },
        EvalCase {
            id: "eval-target-codex-bullets".into(),
            name: "target Codex: short bullets".into(),
            request: "the History tab takes several seconds to open, fix it".into(),
            language: "en".into(),
            must_keep: vec!["History".into()],
            forbidden_patterns: Vec::new(),
            expected_lead_command: None,
            max_chars: None,
            enabled: true,
            output_assertions: OutputAssertions::default(),
        },
        EvalCase {
            id: "eval-english-naming-vi-labels".into(),
            name: "English request naming Vietnamese labels".into(),
            request: "Rename tab Lịch sử to Nhật ký".into(),
            language: "en".into(),
            must_keep: vec!["Lịch sử".into(), "Nhật ký".into()],
            forbidden_patterns: Vec::new(),
            expected_lead_command: None,
            max_chars: None,
            enabled: true,
            output_assertions: OutputAssertions::default(),
        },
    ]
}

/// Suíte inicial completa: os 2 casos padrão (PT-BR/EN) + os 8 casos de referência.
pub fn starter_eval_suite() -> Vec<EvalCase> {
    let mut suite = default_eval_cases();
    suite.extend(reference_eval_cases());
    suite
}

/// Valida e compila um padrão regex proibido aplicando limites de memória e DFA.
pub fn validate_forbidden_pattern(pattern: &str) -> Result<Regex, String> {
    let trimmed = pattern.trim();
    if trimmed.is_empty() {
        return Err("empty regex pattern".to_string());
    }
    RegexBuilder::new(trimmed)
        .size_limit(EVAL_REGEX_SIZE_LIMIT)
        .dfa_size_limit(EVAL_REGEX_DFA_SIZE_LIMIT)
        .build()
        .map_err(|err| err.to_string())
}

/// Normaliza uma lista de casos de avaliação: remove pedidos vazios, limpa espaços,
/// garante IDs únicos e respeita [`MAX_EVAL_CASES`].
pub fn sanitize_eval_cases(cases: Vec<EvalCase>) -> Vec<EvalCase> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (idx, mut case) in cases.into_iter().enumerate() {
        case.request = case.request.trim().to_string();
        if case.request.is_empty() {
            continue;
        }
        case.name = case.name.trim().to_string();
        case.language = {
            let l = case.language.trim();
            if l.is_empty() {
                "auto".to_string()
            } else {
                l.to_string()
            }
        };
        case.must_keep = case
            .must_keep
            .into_iter()
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .collect();
        case.forbidden_patterns = case
            .forbidden_patterns
            .into_iter()
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty())
            .collect();
        case.expected_lead_command = case
            .expected_lead_command
            .map(|c| c.trim().to_string())
            .filter(|c| !c.is_empty());
        case.max_chars = case.max_chars.filter(|&n| n > 0);
        case.output_assertions = case.output_assertions.sanitize();
        let mut id = case.id.trim().to_string();
        if id.is_empty() {
            id = format!("case-{}", idx + 1);
        }
        if !seen.insert(id.clone()) {
            let mut suffix = 2usize;
            while !seen.insert(format!("{id}-{suffix}")) {
                suffix += 1;
            }
            id = format!("{id}-{suffix}");
        }
        case.id = id;
        out.push(case);
        if out.len() >= MAX_EVAL_CASES {
            break;
        }
    }
    out
}

/// Mescla casos importados ou de exemplo na lista existente sem duplicar IDs.
/// Retorna `(lista_resultante, quantidade_adicionada_ou_atualizada)`.
pub fn merge_eval_cases(existing: &[EvalCase], incoming: Vec<EvalCase>) -> (Vec<EvalCase>, usize) {
    let mut list = existing.to_vec();
    let mut added_or_updated = 0usize;
    for case in sanitize_eval_cases(incoming) {
        if let Some(slot) = list.iter_mut().find(|c| c.id == case.id) {
            if *slot != case {
                *slot = case;
                added_or_updated += 1;
            }
        } else if list.len() < MAX_EVAL_CASES {
            list.push(case);
            added_or_updated += 1;
        }
    }
    (list, added_or_updated)
}

#[derive(Deserialize)]
struct FixtureCaseRaw {
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: String,
    #[serde(alias = "prompt")]
    request: String,
    #[serde(default = "default_language", alias = "expectedLanguage")]
    language: String,
    #[serde(default, alias = "mustKeep")]
    must_keep: Vec<String>,
    #[serde(default, alias = "forbiddenPatterns")]
    forbidden_patterns: Vec<String>,
    #[serde(default, alias = "forbidHeadingsPattern")]
    forbid_headings_pattern: Option<String>,
    #[serde(default, alias = "forbidImplPathsPattern")]
    forbid_impl_paths_pattern: Option<String>,
    #[serde(default, alias = "expectedLeadCommand")]
    expected_lead_command: Option<String>,
    #[serde(default, alias = "maxChars")]
    max_chars: Option<usize>,
    #[serde(default = "default_true")]
    enabled: bool,
    #[serde(default, alias = "outputAssertions", alias = "output_assertions")]
    output_assertions: OutputAssertions,
}

impl From<FixtureCaseRaw> for EvalCase {
    fn from(raw: FixtureCaseRaw) -> Self {
        let mut forbidden = raw.forbidden_patterns;
        if let Some(p) = raw.forbid_headings_pattern
            && !p.trim().is_empty()
        {
            forbidden.push(p);
        }
        if let Some(p) = raw.forbid_impl_paths_pattern
            && !p.trim().is_empty()
        {
            forbidden.push(p);
        }
        EvalCase {
            id: raw.id,
            name: raw.name,
            request: raw.request,
            language: raw.language,
            must_keep: raw.must_keep,
            forbidden_patterns: forbidden,
            expected_lead_command: raw.expected_lead_command,
            max_chars: raw.max_chars,
            enabled: raw.enabled,
            output_assertions: raw.output_assertions,
        }
    }
}

#[derive(Deserialize)]
struct CasesWrapper {
    cases: Vec<FixtureCaseRaw>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FixturesRootWrapper {
    eval_fixtures: CasesWrapper,
}

/// Faz o parse de um JSON contendo casos de avaliação nos formatos:
/// - `{ "cases": [...] }` (formato exportado pelo PromptLens)
/// - `[...]` (lista direta de `EvalCase`)
/// - `{ "evalFixtures": { "cases": [...] } }` (formato de `docs/fork-reference/fixtures-eval.json`)
pub fn parse_eval_cases_json(raw: &str) -> Result<Vec<EvalCase>, serde_json::Error> {
    let value: serde_json::Value = serde_json::from_str(raw)?;
    let parsed: Vec<FixtureCaseRaw> = if value.is_array() {
        serde_json::from_value(value)?
    } else if value.get("cases").is_some() {
        serde_json::from_value::<CasesWrapper>(value)?.cases
    } else if value.get("evalFixtures").is_some() {
        serde_json::from_value::<FixturesRootWrapper>(value)?
            .eval_fixtures
            .cases
    } else {
        serde_json::from_value::<CasesWrapper>(value)?.cases
    };
    Ok(sanitize_eval_cases(
        parsed.into_iter().map(EvalCase::from).collect(),
    ))
}

/// Resultado das verificações determinísticas para um caso de avaliação.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaseCheckResult {
    pub case_id: String,
    pub case_label: String,
    pub request: String,
    pub language_code: String,
    pub language_name: String,
    pub keeps_terms: bool,
    pub no_forbidden: bool,
    pub keeps_lead_command: bool,
    pub keeps_rules: bool,
    pub keeps_language: bool,
    pub keeps_sections: bool,
    pub within_budget: bool,
    pub has_forbidden_patterns: bool,
    pub has_expected_lead_command: bool,
    pub system_chars: usize,
    pub user_chars: usize,
    pub prompt_chars: usize,
    pub max_chars: Option<usize>,
    pub missing_terms: Vec<String>,
    pub matched_forbidden: Vec<String>,
    pub invalid_patterns: Vec<String>,
    pub missing_rules: Vec<String>,
    pub missing_custom_instructions: bool,
    pub missing_agent_hint: bool,
    pub lead_command_mismatch: Option<String>,
}

impl CaseCheckResult {
    /// `true` quando todas as verificações aplicáveis passaram.
    pub fn passed(&self) -> bool {
        self.keeps_terms
            && self.no_forbidden
            && self.keeps_lead_command
            && self.keeps_rules
            && self.keeps_language
            && self.keeps_sections
            && self.within_budget
    }

    /// Quantidade de verificações aprovadas (0..=7).
    pub fn passed_count(&self) -> usize {
        [
            self.keeps_terms,
            self.no_forbidden,
            self.keeps_lead_command,
            self.keeps_rules,
            self.keeps_language,
            self.keeps_sections,
            self.within_budget,
        ]
        .into_iter()
        .filter(|ok| *ok)
        .count()
    }

    /// Quantidade total de verificações (7).
    pub fn total_checks(&self) -> usize {
        7
    }
}

/// Relatório completo da avaliação offline de uma [`Structure`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StructureEvalReport {
    pub structure_id: String,
    pub structure_label: String,
    pub cases: Vec<CaseCheckResult>,
}

impl StructureEvalReport {
    /// `true` quando há ao menos um caso avaliado e todos passaram integralmente.
    pub fn passed(&self) -> bool {
        !self.cases.is_empty() && self.cases.iter().all(CaseCheckResult::passed)
    }

    /// Quantidade de casos aprovados neste relatório.
    pub fn passed_cases_count(&self) -> usize {
        self.cases.iter().filter(|c| c.passed()).count()
    }

    /// Comprimento médio em caracteres do prompt de sistema montado.
    pub fn avg_system_chars(&self) -> usize {
        if self.cases.is_empty() {
            return 0;
        }
        let total: usize = self.cases.iter().map(|c| c.system_chars).sum();
        total / self.cases.len()
    }
}

/// Verifica se o prompt montado preserva arquivo, restrição, idioma e seções da estrutura.
pub fn check_prompt_assembly(
    system: &str,
    user: &str,
    file: &str,
    constraint: &str,
    language: &str,
    sections: &[String],
) -> [bool; 4] {
    [
        user.contains(file),
        user.contains(constraint),
        system.contains(&format!("Write the final prompt in {language}.")),
        !sections.is_empty()
            && sections
                .iter()
                .all(|s| !s.trim().is_empty() && system.contains(s.trim())),
    ]
}

fn check_language_instruction(system: &str, effective_lang: &str, request_for_lang: &str) -> bool {
    let resolved = if effective_lang == "auto" {
        detect_language(request_for_lang)
    } else {
        Some(effective_lang)
    };
    if let Some(name) = resolved.and_then(language_name) {
        system.contains(&format!("Write the final prompt in {name}."))
    } else {
        system.contains("Write the final prompt in the language the text inside <request>")
    }
}

/// Prompt montado e metadados de idioma/comando resolvidos para um [`EvalCase`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AssembledEvalPrompt {
    pub(crate) active_command: Option<String>,
    pub(crate) request_body: String,
    pub(crate) effective_lang: String,
    pub(crate) resolved_lang_code: String,
    pub(crate) system: String,
    pub(crate) user: String,
}

/// Monta o prompt de sistema, mensagem de usuário e metadados resolvidos para um [`EvalCase`].
pub(crate) fn assemble_eval_prompt(
    structure: &Structure,
    case: &EvalCase,
    ctx: &EvalContext,
) -> AssembledEvalPrompt {
    let known_triggers: Vec<String> = case.expected_lead_command.iter().cloned().collect();
    let trimmed = case.request.trim();
    let (active_command, request_body) = match split_lead_command(trimmed, &known_triggers, false) {
        Some(lead) => (Some(lead.command), lead.rest),
        None => (None, trimmed.to_string()),
    };

    let effective_lang = if case.language.trim().is_empty() || case.language.trim() == "auto" {
        if ctx.output_language.trim().is_empty() {
            "auto"
        } else {
            ctx.output_language.trim()
        }
    } else {
        case.language.trim()
    };

    let system = build_system_prompt(&SystemPromptInput {
        target: crate::prompts::OptimizationTarget::UserPrompt,
        style: ctx.style,
        structure: Some(structure),
        agent: ctx.agent.as_deref(),
        active_command: active_command.as_deref(),
        has_skills_catalog: false,
        language: effective_lang,
        request_for_lang: &request_body,
        custom: &ctx.custom_instructions,
        rules: &ctx.rules,
        skill_directive: None,
        swarm_directive: None,
    });
    let user = build_user_message(&[], &request_body, &[], &[]);

    let resolved_lang_code = if effective_lang == "auto" {
        detect_language(&request_body).unwrap_or("auto").to_string()
    } else {
        effective_lang.to_string()
    };

    AssembledEvalPrompt {
        active_command,
        request_body,
        effective_lang: effective_lang.to_string(),
        resolved_lang_code,
        system,
        user,
    }
}

fn evaluate_single_case(
    structure: &Structure,
    case: &EvalCase,
    ctx: &EvalContext,
) -> CaseCheckResult {
    let AssembledEvalPrompt {
        active_command,
        request_body,
        effective_lang,
        resolved_lang_code,
        system,
        user,
    } = assemble_eval_prompt(structure, case, ctx);

    let missing_terms: Vec<String> = case
        .must_keep
        .iter()
        .filter(|term| {
            let t = term.trim();
            !t.is_empty() && !user.contains(t) && !system.contains(t)
        })
        .cloned()
        .collect();
    let keeps_terms = missing_terms.is_empty();

    let mut matched_forbidden = Vec::new();
    let mut invalid_patterns = Vec::new();
    for pat in &case.forbidden_patterns {
        let trimmed_pat = pat.trim();
        if trimmed_pat.is_empty() {
            continue;
        }
        match validate_forbidden_pattern(trimmed_pat) {
            Ok(re) => {
                if re.is_match(&system) || re.is_match(&user) {
                    matched_forbidden.push(trimmed_pat.to_string());
                }
            }
            Err(_) => {
                invalid_patterns.push(trimmed_pat.to_string());
            }
        }
    }
    let no_forbidden = matched_forbidden.is_empty() && invalid_patterns.is_empty();

    let lead_command_mismatch = match case.expected_lead_command.as_deref() {
        Some(expected) => {
            let matches_detected = active_command.as_deref() == Some(expected);
            let in_system = system.contains(&format!("`{expected}`"));
            if matches_detected && in_system {
                None
            } else {
                Some(expected.to_string())
            }
        }
        None => None,
    };
    let keeps_lead_command = lead_command_mismatch.is_none();

    let missing_rules: Vec<String> = ctx
        .rules
        .iter()
        .filter(|rule| {
            let r = rule.trim();
            !r.is_empty() && !system.contains(r)
        })
        .cloned()
        .collect();
    let missing_custom_instructions = !ctx.custom_instructions.trim().is_empty()
        && !system.contains(ctx.custom_instructions.trim());
    let missing_agent_hint = ctx
        .agent
        .as_deref()
        .and_then(agent_hint)
        .is_some_and(|hint| !system.contains(hint));
    let keeps_rules =
        missing_rules.is_empty() && !missing_custom_instructions && !missing_agent_hint;

    let keeps_language = check_language_instruction(&system, &effective_lang, &request_body);
    let keeps_sections = !structure.sections.is_empty()
        && structure
            .sections
            .iter()
            .all(|s| !s.trim().is_empty() && system.contains(s.trim()));

    let system_chars = system.chars().count();
    let user_chars = user.chars().count();
    let prompt_chars = system_chars + user_chars;
    let within_budget = case.max_chars.is_none_or(|max| prompt_chars <= max);

    let resolved_lang_name = language_name(&resolved_lang_code)
        .unwrap_or("Auto")
        .to_string();

    CaseCheckResult {
        case_id: case.id.clone(),
        case_label: case.display_label().to_string(),
        request: case.request.clone(),
        language_code: resolved_lang_code,
        language_name: resolved_lang_name,
        keeps_terms,
        no_forbidden,
        keeps_lead_command,
        keeps_rules,
        keeps_language,
        keeps_sections,
        within_budget,
        has_forbidden_patterns: !case.forbidden_patterns.is_empty(),
        has_expected_lead_command: case.expected_lead_command.is_some(),
        system_chars,
        user_chars,
        prompt_chars,
        max_chars: case.max_chars,
        missing_terms,
        matched_forbidden,
        invalid_patterns,
        missing_rules,
        missing_custom_instructions,
        missing_agent_hint,
        lead_command_mismatch,
    }
}

/// Avalia uma estrutura de prompt contra os casos habilitados usando o contexto ativo,
/// 100% offline e sem chamadas de rede.
pub fn evaluate_structure(
    structure: &Structure,
    cases: &[EvalCase],
    ctx: &EvalContext,
) -> StructureEvalReport {
    let results = cases
        .iter()
        .filter(|c| c.enabled && !c.request.trim().is_empty())
        .map(|case| evaluate_single_case(structure, case, ctx))
        .collect();

    StructureEvalReport {
        structure_id: structure.id.clone(),
        structure_label: structure.label.clone(),
        cases: results,
    }
}

/// Avalia duas estruturas lado a lado offline usando os mesmos casos e contexto ativo.
pub fn compare_structures(
    a: &Structure,
    b: &Structure,
    cases: &[EvalCase],
    ctx: &EvalContext,
) -> (StructureEvalReport, StructureEvalReport) {
    (
        evaluate_structure(a, cases, ctx),
        evaluate_structure(b, cases, ctx),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::built_in_structures;

    #[test]
    fn detects_lost_requirements() {
        assert_eq!(
            check_prompt_assembly(
                "Goal",
                "auth.ts",
                "auth.ts",
                "preserve",
                "English",
                &["Goal".into()],
            ),
            [true, false, false, true]
        );
    }

    #[test]
    fn built_in_structures_pass_all_default_cases() {
        let defaults = default_eval_cases();
        let ctx = EvalContext::default();
        for structure in built_in_structures() {
            let report = evaluate_structure(&structure, &defaults, &ctx);
            assert!(
                report.passed(),
                "built-in structure '{}' failed: {:?}",
                structure.id,
                report.cases
            );
            assert_eq!(report.cases.len(), defaults.len());
            assert!(report.avg_system_chars() > 0);
            for case in &report.cases {
                assert_eq!(case.passed_count(), 7);
                assert!(case.system_chars > 0);
            }
        }
    }

    #[test]
    fn empty_or_blank_sections_fail_sections_check() {
        let defaults = default_eval_cases();
        let ctx = EvalContext::default();
        let empty = Structure {
            id: "empty".into(),
            label: "Empty".into(),
            sections: vec![],
        };
        let report = evaluate_structure(&empty, &defaults, &ctx);
        assert!(!report.passed());
        for case in &report.cases {
            assert!(case.keeps_terms);
            assert!(case.no_forbidden);
            assert!(case.keeps_lead_command);
            assert!(case.keeps_rules);
            assert!(case.keeps_language);
            assert!(!case.keeps_sections);
            assert!(case.within_budget);
            assert_eq!(case.passed_count(), 6);
        }

        let blank = Structure {
            id: "blank".into(),
            label: "Blank".into(),
            sections: vec!["Goal".into(), "   ".into()],
        };
        let blank_report = evaluate_structure(&blank, &defaults, &ctx);
        assert!(!blank_report.passed());
        assert!(blank_report.cases.iter().all(|c| !c.keeps_sections));
    }

    #[test]
    fn compare_structures_reports_both_variants_with_char_counts() {
        let short = Structure {
            id: "a".into(),
            label: "Short".into(),
            sections: vec!["Goal".into(), "Steps".into()],
        };
        let detailed = Structure {
            id: "b".into(),
            label: "Detailed".into(),
            sections: vec![
                "Goal".into(),
                "Constraints".into(),
                "Edge Cases".into(),
                "Tests".into(),
            ],
        };
        let defaults = default_eval_cases();
        let ctx = EvalContext::default();
        let (rep_a, rep_b) = compare_structures(&short, &detailed, &defaults, &ctx);
        assert!(rep_a.passed());
        assert!(rep_b.passed());
        assert_eq!(rep_a.structure_id, "a");
        assert_eq!(rep_b.structure_id, "b");
        assert!(rep_b.avg_system_chars() > rep_a.avg_system_chars());
    }

    #[test]
    fn custom_assertions_catch_missing_terms_forbidden_regex_and_char_budget() {
        let structure = Structure {
            id: "s".into(),
            label: "Simple".into(),
            sections: vec!["Goal".into(), "Steps".into()],
        };
        let case = EvalCase {
            id: "custom-1".into(),
            name: "Custom failing case".into(),
            request: "Fix login bug in src/auth.rs".into(),
            language: "en".into(),
            must_keep: vec!["src/auth.rs".into(), "NON_EXISTENT_TOKEN".into()],
            forbidden_patterns: vec![r"src/auth\.rs".into()],
            expected_lead_command: Some("/tdd".into()),
            max_chars: Some(100),
            enabled: true,
            output_assertions: OutputAssertions::default(),
        };
        let report = evaluate_structure(&structure, &[case], &EvalContext::default());
        assert!(!report.passed());
        let res = &report.cases[0];
        assert!(!res.keeps_terms);
        assert_eq!(res.missing_terms, vec!["NON_EXISTENT_TOKEN".to_string()]);
        assert!(!res.no_forbidden);
        assert_eq!(res.matched_forbidden, vec![r"src/auth\.rs".to_string()]);
        assert!(!res.keeps_lead_command);
        assert_eq!(res.lead_command_mismatch.as_deref(), Some("/tdd"));
        assert!(!res.within_budget);
    }

    #[test]
    fn active_context_rules_custom_instructions_and_agent_are_included() {
        let structure = Structure {
            id: "s".into(),
            label: "Simple".into(),
            sections: vec!["Goal".into()],
        };
        let ctx = EvalContext {
            rules: vec![
                "Never break backwards compatibility".into(),
                "Always include verification commands".into(),
            ],
            custom_instructions: "Keep output crisp and actionable.".into(),
            agent: Some("claude".into()),
            style: Style::Bugfix,
            output_language: "pt".into(),
        };
        let case = EvalCase {
            id: "ctx-1".into(),
            name: "Active context".into(),
            request: "Corrija o timeout no worker".into(),
            language: "auto".into(),
            must_keep: vec!["timeout".into()],
            forbidden_patterns: Vec::new(),
            expected_lead_command: None,
            max_chars: None,
            enabled: true,
            output_assertions: OutputAssertions::default(),
        };
        let report = evaluate_structure(&structure, &[case], &ctx);
        assert!(report.passed());
        let res = &report.cases[0];
        assert!(res.keeps_rules);
        assert!(res.keeps_language);
        assert_eq!(res.language_code, "pt");
        assert!(res.missing_rules.is_empty());
        assert!(!res.missing_custom_instructions);
        assert!(!res.missing_agent_hint);
    }

    #[test]
    fn disabled_cases_are_skipped_during_evaluation() {
        let structure = built_in_structures().into_iter().next().unwrap();
        let mut cases = default_eval_cases();
        cases[1].enabled = false;
        let report = evaluate_structure(&structure, &cases, &EvalContext::default());
        assert_eq!(report.cases.len(), 1);
        assert_eq!(report.cases[0].case_id, "default-pt");
        assert!(report.passed());
    }

    #[test]
    fn invalid_and_oversized_regexes_fail_safely_without_panicking() {
        assert!(validate_forbidden_pattern("[unclosed").is_err());
        assert!(validate_forbidden_pattern("a{1000000}").is_err());
        assert!(validate_forbidden_pattern(r"\bfoo\b").is_ok());

        let structure = built_in_structures().into_iter().next().unwrap();
        let case = EvalCase {
            id: "bad-re".into(),
            name: "Bad regex".into(),
            request: "Refactor parser".into(),
            language: "en".into(),
            must_keep: vec!["parser".into()],
            forbidden_patterns: vec!["[unclosed".into()],
            expected_lead_command: None,
            max_chars: None,
            enabled: true,
            output_assertions: OutputAssertions::default(),
        };
        let report = evaluate_structure(&structure, &[case], &EvalContext::default());
        assert!(!report.passed());
        assert!(!report.cases[0].no_forbidden);
        assert_eq!(
            report.cases[0].invalid_patterns,
            vec!["[unclosed".to_string()]
        );
    }

    #[test]
    fn starter_suite_contains_default_and_eight_reference_cases() {
        let refs = reference_eval_cases();
        assert_eq!(refs.len(), 8);
        let suite = starter_eval_suite();
        assert_eq!(suite.len(), 10);
        assert!(suite.iter().any(|c| c.id == "default-pt"));
        assert!(suite.iter().any(|c| c.id == "default-en"));
        assert!(suite.iter().any(|c| c.id == "eval-concise-rename"));
        assert!(
            suite
                .iter()
                .any(|c| c.id == "eval-english-naming-vi-labels")
        );
    }

    #[test]
    fn parse_eval_cases_json_supports_array_wrapper_and_fixtures_root() {
        let mut defaults = default_eval_cases();
        defaults[0].forbidden_patterns = vec![r"\brm -rf\b".into()];
        defaults[0].expected_lead_command = Some("/review".into());
        defaults[0].max_chars = Some(4096);

        let array_json = serde_json::to_string(&defaults).unwrap();
        assert_eq!(parse_eval_cases_json(&array_json).unwrap(), defaults);

        let wrapped = format!(r#"{{"version":1,"cases":{array_json}}}"#);
        assert_eq!(parse_eval_cases_json(&wrapped).unwrap(), defaults);

        let fixtures_raw = include_str!("../../../docs/fork-reference/fixtures-eval.json");
        let parsed = parse_eval_cases_json(fixtures_raw).unwrap();
        assert_eq!(parsed.len(), 8);
        assert_eq!(parsed[0].id, "eval-concise-rename");
        assert_eq!(parsed[0].max_chars, Some(800));
        assert_eq!(parsed[2].expected_lead_command.as_deref(), Some("/tdd"));
        assert!(!parsed[3].forbidden_patterns.is_empty());
        assert!(parsed.iter().all(|c| c.output_assertions.is_empty()));
    }

    #[test]
    fn output_assertions_evaluate_every_deterministic_rule_type() {
        let assertions = OutputAssertions {
            contains: vec!["auth.ts".into(), "zero downtime".into()],
            forbidden_regex: vec![r"(?i)\bTODO\b".into()],
            must_be_json: false,
            required_sections: vec!["Goal".into(), "Verification".into()],
            max_chars: Some(200),
            max_latency_ms: Some(1500),
        };
        let passing_output =
            "## Goal\nUpdate auth.ts with zero downtime.\n\n## Verification\nRun tests.";
        let pass_report = evaluate_output_assertions(passing_output, 850, &assertions);
        assert!(pass_report.passed(), "expected pass: {pass_report:?}");
        assert_eq!(pass_report.passed_count(), 7);
        assert_eq!(pass_report.total_count(), 7);
        assert!(pass_report.failure_reasons().is_empty());

        let failing_output = "## Goal\nTODO: fix auth.ts\n".repeat(12);
        let fail_report = evaluate_output_assertions(&failing_output, 2200, &assertions);
        assert!(!fail_report.passed());
        assert!(
            fail_report
                .checks
                .iter()
                .any(|c| c.kind == AssertionKind::Contains && !c.passed)
        );
        assert!(
            fail_report
                .checks
                .iter()
                .any(|c| c.kind == AssertionKind::ForbiddenRegex && !c.passed)
        );
        assert!(
            fail_report
                .checks
                .iter()
                .any(|c| c.kind == AssertionKind::RequiredSection && !c.passed)
        );
        assert!(
            fail_report
                .checks
                .iter()
                .any(|c| c.kind == AssertionKind::MaxChars && !c.passed)
        );
        assert!(
            fail_report
                .checks
                .iter()
                .any(|c| c.kind == AssertionKind::MaxLatencyMs && !c.passed)
        );
        assert_eq!(fail_report.failure_reasons().len(), 5);
    }

    #[test]
    fn output_assertions_validate_json_and_handle_invalid_or_oversized_regex() {
        let json_assertions = OutputAssertions {
            must_be_json: true,
            ..Default::default()
        };
        assert!(
            evaluate_output_assertions(r#"{"ok": true, "items": [1, 2]}"#, 10, &json_assertions)
                .passed()
        );
        let bad_json = evaluate_output_assertions("not json {", 10, &json_assertions);
        assert!(!bad_json.passed());
        assert_eq!(bad_json.checks[0].kind, AssertionKind::ValidJson);

        let bad_regex_assertions = OutputAssertions {
            forbidden_regex: vec!["[unclosed".into(), "a{1000000}".into()],
            ..Default::default()
        };
        let bad_re_report = evaluate_output_assertions("hello world", 10, &bad_regex_assertions);
        assert!(!bad_re_report.passed());
        assert_eq!(bad_re_report.passed_count(), 0);
        assert_eq!(bad_re_report.total_count(), 2);
        assert!(bad_re_report.checks.iter().all(|c| {
            c.kind == AssertionKind::ForbiddenRegex
                && !c.passed
                && c.reason
                    .as_deref()
                    .is_some_and(|r| r.contains("Invalid regex"))
        }));
    }

    #[test]
    fn eval_case_backward_compatible_json_deserialization_with_and_without_output_assertions() {
        let legacy_json = r#"{
            "version": 1,
            "cases": [
                {
                    "id": "legacy-1",
                    "name": "Legacy",
                    "request": "Refactor parser",
                    "language": "en",
                    "mustKeep": ["parser"],
                    "enabled": true
                }
            ]
        }"#;
        let legacy = parse_eval_cases_json(legacy_json).unwrap();
        assert_eq!(legacy.len(), 1);
        assert!(legacy[0].output_assertions.is_empty());

        let with_assertions_json = r#"{
            "version": 1,
            "cases": [
                {
                    "id": "live-1",
                    "request": "Return JSON summary",
                    "outputAssertions": {
                        "contains": ["summary"],
                        "forbiddenRegex": ["(?i)error"],
                        "mustBeJson": true,
                        "requiredSections": ["Goal"],
                        "maxChars": 500,
                        "maxLatencyMs": 2000
                    }
                }
            ]
        }"#;
        let parsed = parse_eval_cases_json(with_assertions_json).unwrap();
        assert_eq!(parsed.len(), 1);
        let oa = &parsed[0].output_assertions;
        assert_eq!(oa.contains, vec!["summary"]);
        assert_eq!(oa.forbidden_regex, vec!["(?i)error"]);
        assert!(oa.must_be_json);
        assert_eq!(oa.required_sections, vec!["Goal"]);
        assert_eq!(oa.max_chars, Some(500));
        assert_eq!(oa.max_latency_ms, Some(2000));

        // Round-trip serialization preserves outputAssertions and omits it when empty.
        let serialized_legacy = serde_json::to_string(&legacy[0]).unwrap();
        assert!(!serialized_legacy.contains("outputAssertions"));
        let serialized_live = serde_json::to_string(&parsed[0]).unwrap();
        assert!(serialized_live.contains("outputAssertions"));
        assert_eq!(
            parse_eval_cases_json(&format!("[{serialized_live}]")).unwrap(),
            parsed
        );
    }
}
