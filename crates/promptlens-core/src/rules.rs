//! Regras (globais e por projeto) e estruturas de prompt (`src/rules.ts` do fork).

use serde::{Deserialize, Serialize};

pub const MAX_RULES: usize = 1000;
pub const MAX_RULE_CHARS: usize = 500;
pub const MAX_STRUCTURES: usize = 20;
pub const MAX_SECTIONS: usize = 12;
pub const SCOPE_CHARS: usize = 200;
pub const PROJECT_SCOPE: &str = "project:";

/// Uma regra do usuário. `scope` vazio = global; `project:<caminho canônico>` = só
/// naquele projeto; qualquer outro valor é o formato legado (< 2.6.5): nome do workspace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rule {
    pub id: String,
    pub text: String,
    #[serde(default)]
    pub scope: String,
    #[serde(default = "enabled_default")]
    pub enabled: bool,
}

fn enabled_default() -> bool {
    true
}

/// Estrutura de prompt: lista ordenada de seções (cabeçalhos).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Structure {
    pub id: String,
    pub label: String,
    pub sections: Vec<String>,
}

struct BuiltIn(&'static str, &'static str, &'static [&'static str]);

const BUILT_INS: &[BuiltIn] = &[
    BuiltIn(
        "brief",
        "Task brief",
        &[
            "Goal",
            "Background",
            "Requirements",
            "Constraints / out of scope",
            "Edge cases",
            "Acceptance criteria",
            "Assumptions / questions",
        ],
    ),
    BuiltIn("steps", "Steps", &["Goal", "Steps", "Verify"]),
    BuiltIn(
        "spec",
        "Feature spec (SDD)",
        &[
            "Goal & user value",
            "User scenarios",
            "Functional requirements",
            "Out of scope",
            "Edge cases",
            "Success criteria",
            "Open questions",
        ],
    ),
    BuiltIn(
        "plan",
        "Technical plan (SDD)",
        &[
            "Context & spec reference",
            "Architecture & affected areas",
            "Data & API contracts",
            "Risks & mitigations",
            "Verification plan",
        ],
    ),
];

/// As quatro estruturas embutidas (`brief`, `steps`, `spec`, `plan`).
pub fn built_in_structures() -> Vec<Structure> {
    BUILT_INS
        .iter()
        .map(|b| Structure {
            id: b.0.to_string(),
            label: b.1.to_string(),
            sections: b.2.iter().map(|s| s.to_string()).collect(),
        })
        .collect()
}

/// Procura primeiro nas embutidas e depois nas personalizadas.
pub fn find_structure(id: &str, custom: &[Structure]) -> Option<Structure> {
    built_in_structures()
        .into_iter()
        .find(|s| s.id == id)
        .or_else(|| custom.iter().find(|s| s.id == id).cloned())
}

/// Escopo de um projeto a partir da chave canônica (ver `storage::canonical_project_key`).
pub fn project_scope(canonical_path: &str) -> String {
    let path: String = canonical_path
        .chars()
        .take(SCOPE_CHARS - PROJECT_SCOPE.len())
        .collect();
    format!("{PROJECT_SCOPE}{path}")
}

/// Contexto onde a regra é avaliada: workspace (legado) e projeto ativo.
pub fn rule_applies(rule: &Rule, workspace: &str, project: Option<&str>) -> bool {
    if rule.scope.is_empty() {
        return true;
    }
    if rule.scope.starts_with(PROJECT_SCOPE) {
        return project.is_some_and(|p| rule.scope == project_scope(p));
    }
    rule.scope == workspace
}

/// Textos das regras habilitadas que valem para este contexto, na ordem de cadastro.
pub fn applicable_rules(rules: &[Rule], workspace: &str, project: Option<&str>) -> Vec<String> {
    rules
        .iter()
        .filter(|r| r.enabled && !r.text.trim().is_empty() && rule_applies(r, workspace, project))
        .map(|r| r.text.trim().to_string())
        .collect()
}

/// Aplica os limites do fork: texto aparado e cortado, vazias descartadas, no máximo `MAX_RULES`.
pub fn sanitize_rules(rules: Vec<Rule>) -> Vec<Rule> {
    rules
        .into_iter()
        .filter_map(|mut r| {
            r.text = r.text.trim().chars().take(MAX_RULE_CHARS).collect();
            r.scope = r.scope.chars().take(SCOPE_CHARS).collect();
            (!r.text.is_empty() && !r.id.is_empty()).then_some(r)
        })
        .take(MAX_RULES)
        .collect()
}

/// Aplica os limites às estruturas personalizadas (ids únicos, não conflitam com embutidas).
pub fn sanitize_structures(list: Vec<Structure>) -> Vec<Structure> {
    let mut seen: Vec<String> = built_in_structures().into_iter().map(|s| s.id).collect();
    let mut out = Vec::new();
    for mut s in list {
        s.label = s.label.trim().to_string();
        s.sections = s
            .sections
            .iter()
            .map(|x| x.trim().to_string())
            .filter(|x| !x.is_empty())
            .take(MAX_SECTIONS)
            .collect();
        if s.id.is_empty() || s.label.is_empty() || s.sections.is_empty() || seen.contains(&s.id) {
            continue;
        }
        seen.push(s.id.clone());
        out.push(s);
        if out.len() >= MAX_STRUCTURES {
            break;
        }
    }
    out
}

/// Modo rápido exibido na barra flutuante: um estilo ou uma estrutura.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuickMode {
    Style {
        id: &'static str,
        label: &'static str,
    },
    Structure {
        id: String,
        label: String,
    },
}

impl QuickMode {
    pub fn label(&self) -> &str {
        match self {
            QuickMode::Style { label, .. } => label,
            QuickMode::Structure { label, .. } => label,
        }
    }
}

/// Estilos (menos `custom`) seguidos das estruturas embutidas e personalizadas.
/// Inclui `Feature spec (SDD)` (estrutura `spec`).
pub fn quick_modes(custom: &[Structure]) -> Vec<QuickMode> {
    let mut modes: Vec<QuickMode> = crate::prompts::Style::ALL
        .iter()
        .filter(|s| **s != crate::prompts::Style::Custom)
        .map(|s| QuickMode::Style {
            id: s.as_str(),
            label: s.label(),
        })
        .collect();
    modes.extend(
        built_in_structures()
            .into_iter()
            .chain(custom.iter().cloned())
            .map(|s| QuickMode::Structure {
                id: s.id,
                label: s.label,
            }),
    );
    modes
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(scope: &str) -> Rule {
        Rule {
            id: "r1".into(),
            text: "use pnpm".into(),
            scope: scope.into(),
            enabled: true,
        }
    }

    #[test]
    fn built_in_structures_match_the_fork() {
        let s = built_in_structures();
        assert_eq!(
            s.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(),
            ["brief", "steps", "spec", "plan"]
        );
        assert_eq!(s[0].label, "Task brief");
        assert_eq!(s[0].sections.len(), 7);
        assert_eq!(s[1].sections, ["Goal", "Steps", "Verify"]);
        assert_eq!(s[2].label, "Feature spec (SDD)");
        assert_eq!(s[2].sections[0], "Goal & user value");
        assert_eq!(s[3].label, "Technical plan (SDD)");
        assert_eq!(s[3].sections.len(), 5);
    }

    #[test]
    fn scope_matching_follows_the_fork() {
        assert!(rule_applies(&rule(""), "ws", None));
        let scope = project_scope("c:/work/app");
        assert!(rule_applies(&rule(&scope), "ws", Some("c:/work/app")));
        assert!(!rule_applies(&rule(&scope), "ws", Some("c:/work/other")));
        assert!(!rule_applies(&rule(&scope), "ws", None));
        // legado: escopo = nome do workspace
        assert!(rule_applies(&rule("ws"), "ws", None));
        assert!(!rule_applies(&rule("other"), "ws", None));
    }

    #[test]
    fn applicable_rules_skip_disabled_and_out_of_scope() {
        let mut off = rule("");
        off.enabled = false;
        off.text = "disabled".into();
        let proj = Rule {
            text: "only here".into(),
            ..rule(&project_scope("p"))
        };
        let elsewhere = Rule {
            text: "elsewhere".into(),
            ..rule(&project_scope("q"))
        };
        let list = vec![rule(""), off, proj, elsewhere];
        assert_eq!(
            applicable_rules(&list, "ws", Some("p")),
            ["use pnpm", "only here"]
        );
        assert_eq!(applicable_rules(&list, "ws", None), ["use pnpm"]);
    }

    #[test]
    fn sanitize_rules_enforces_limits() {
        let long = Rule {
            text: "x".repeat(900),
            ..rule("")
        };
        let empty = Rule {
            text: "   ".into(),
            ..rule("")
        };
        let out = sanitize_rules(vec![long, empty, rule("")]);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].text.chars().count(), MAX_RULE_CHARS);
        let many: Vec<Rule> = (0..MAX_RULES + 5).map(|_| rule("")).collect();
        assert_eq!(sanitize_rules(many).len(), MAX_RULES);
    }

    #[test]
    fn sanitize_structures_rejects_conflicts_and_caps_sections() {
        let ok = Structure {
            id: "mine".into(),
            label: "Mine".into(),
            sections: (0..20).map(|i| format!("S{i}")).collect(),
        };
        let clash = Structure {
            id: "spec".into(),
            label: "x".into(),
            sections: vec!["a".into()],
        };
        let blank = Structure {
            id: "b".into(),
            label: "b".into(),
            sections: vec!["  ".into()],
        };
        let out = sanitize_structures(vec![ok, clash, blank]);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].sections.len(), MAX_SECTIONS);
    }

    #[test]
    fn quick_modes_include_feature_spec_sdd() {
        let modes = quick_modes(&[]);
        assert!(modes.iter().any(|m| m.label() == "Feature spec (SDD)"));
        assert!(modes.iter().any(|m| m.label() == "Bug fix"));
        assert!(!modes.iter().any(|m| m.label() == "Custom only"));
    }
}
